use super::{Mode, factor, openings, preflight, related_stage::Kind};
use anyhow::{Context, Result, anyhow, ensure};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use easyapi::wallet::Amount;
use ring::{aead::LessSafeKey, hmac};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, SqliteConnection};
use std::{
    env,
    fs::File,
    io::{Read, Seek, Write},
    path::Path,
};
use zeroize::Zeroizing;

pub(super) const MAX_ROW: usize = 1024 * 1024;

fn convert_record(raw: &str, key: Option<&LessSafeKey>) -> Result<Zeroizing<Vec<u8>>> {
    let mut value: Value = serde_json::from_str(raw).context("invalid source user document")?;
    let obj = value
        .as_object_mut()
        .context("invalid source user structure")?;
    if obj.get("totp_enabled").and_then(Value::as_bool) == Some(true) {
        let encrypted = obj
            .remove("totp_secret_encrypted")
            .context("missing bound factor")?;
        let seed = factor::seed(
            key.context("legacy factor key required")?,
            encrypted.as_str().context("invalid bound factor")?,
        )
        .context("cannot authenticate legacy factor")?;
        obj.insert(
            "easyapi_totp_seed_hex".into(),
            Value::String(hex::encode(seed.as_slice())),
        );
    }
    let plain = Zeroizing::new(serde_json::to_vec(&value).context("cannot encode staging record")?);
    ensure!(
        plain.len() <= MAX_ROW,
        "converted user record exceeds staging bound"
    );
    Ok(plain)
}

#[derive(Default, Serialize)]
pub struct Stats {
    #[serde(skip)]
    pub(super) verified_personal_keys: u64,
    pub inserted: u64,
    pub unchanged: u64,
    pub conflicts: u64,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(super) record_issues: std::collections::BTreeMap<&'static str, u64>,
}
impl Stats {
    pub(super) fn key_issue(&mut self, label: &'static str) {
        self.conflicts += 1;
        *self.record_issues.entry(label).or_default() += 1;
    }
}

/// Anonymous temporary file holds only AEAD ciphertext. The destination write transaction
/// never waits on PostgreSQL or keeps an unbounded number of rows in memory.
pub struct Stage {
    pub(super) antigravity_internal_errors: Option<super::antigravity_internal_errors::Audit>,
    pub(super) openai_selections: Option<super::account_selection::Audit>,
    pub(super) anthropic_capacity: Option<super::anthropic_capacity::Audit>,
    pub(super) billing_dedup: Option<super::billing_dedup::Counts>,
    pub(super) live_cache_audit: Option<super::live_cache::Audit>,
    pub(super) image_cache_audit: Option<super::image_cache::Audit>,
    pub(super) video_cache_audit: Option<super::video_cache::Audit>,
    pub(super) account_import_replay_audit: Option<super::account_import_replays::Audit>,
    pub(super) admin_balance_replay_audit: Option<super::balance_replays::Audit>,
    pub(super) voice_charge_audit: Option<super::voice_charges::Audit>,
    pub(super) moderation_cache_audit: Option<super::prompt_cache::CacheAudit>,
    pub(super) web_search_audit: Option<serde_json::Value>,
    pub(super) security_settings_audit: Option<serde_json::Value>,
    pub(super) setting_rows_audit:
        std::collections::BTreeMap<&'static str, super::auth_source_settings::SettingRowsAudit>,
    pub(super) want_history: bool,
    pub(super) history: Option<super::archive::Audit>,
    pub(super) error_history: Option<super::error_archive::Audit>,
    pub(super) wallet_history: Option<super::wallet_history::Audit>,
    pub(super) grants: Option<super::wallet_grants::Snapshot>,
    pub(super) holds: Option<[i64; 3]>,
    pub(super) orders: Option<super::payment_orders::Audit>,
    pub(super) stock: Option<super::stock_inventory::Audit>,
    pub(super) directory_counts: Option<[i64; 6]>,
    pub(super) payment_config: Option<super::payment_config::Snapshot>,
    pub(super) creation_defaults: Option<super::creation_defaults::Snapshot>,
    pub(super) pending_subscriptions: Option<super::pending_subscriptions::Audit>,
    pub(super) reset_cards: Option<super::reset_cards::Audit>,
    pub(super) reset_keys: Option<i64>,
    pub(super) weekly_keys: Option<i64>,
    pub(super) issue_keys: Option<i64>,
    pub(super) extend_keys: Option<i64>,
    pub(super) bulk_action_keys: Option<i64>,
    pub(super) mode: Mode,
    pub include_admins: bool,
    pub(super) source: String,
    anchor: [u8; 32],
    cipher: XChaCha20Poly1305,
    mac: hmac::Key,
    pub(super) key_index: easyapi::LegacyKeyIndex,
    pub(super) spool: File,
    rows: u64,
    pub(super) related_counts: [u64; 6],
    pub(super) rate_counts: [u64; super::access::INPUT_COUNT],
    pub(super) route_count: Option<i64>,
    pub(super) codex_version_synced_at: Option<i64>,
    pub(super) claude_version_synced_at: Option<i64>,
    pub(super) allow_ungrouped: bool,
    pub(super) allow_errors: bool,
    pub(super) ticket_settings: (bool, bool, bool, bool),
}
impl Stage {
    pub fn open(path: &Path, id: uuid::Uuid, include_admins: bool, mode: Mode) -> Result<Self> {
        let file = env::var_os("EASYAPI_SIGNING_KEY_FILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| path.with_added_extension("session-key"));
        let mut file = File::open(file).context("cannot open existing target key")?;
        let m = file.metadata().context("cannot inspect target key")?;
        ensure!(m.is_file() && m.len() == 32, "invalid target key file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                m.permissions().mode() & 0o077 == 0,
                "target key must be owner-only"
            );
        }
        let mut root = Zeroizing::new([0; 32]);
        file.read_exact(root.as_mut_slice())
            .context("cannot read target key")?;
        let kdf = hkdf::Hkdf::<Sha256>::new(None, root.as_slice());
        let mut key = Zeroizing::new([0u8; 32]);
        kdf.expand(b"EasyApi/legacy-user-stage/aead/v1", key.as_mut_slice())
            .map_err(|_| anyhow!("cannot derive staging key"))?;
        let cipher = XChaCha20Poly1305::new_from_slice(key.as_slice())
            .map_err(|_| anyhow!("cannot initialize staging key"))?;
        kdf.expand(b"EasyApi/legacy-user-stage/index/v1", key.as_mut_slice())
            .map_err(|_| anyhow!("cannot derive staging index key"))?;
        Ok(Self {
            codex_version_synced_at: None,
            claude_version_synced_at: None,
            moderation_cache_audit: None,
            antigravity_internal_errors: None,
            openai_selections: None,
            anthropic_capacity: None,
            live_cache_audit: None,
            image_cache_audit: None,
            video_cache_audit: None,
            account_import_replay_audit: None,
            admin_balance_replay_audit: None,
            voice_charge_audit: None,
            billing_dedup: None,
            security_settings_audit: None,
            web_search_audit: None,
            setting_rows_audit: Default::default(),
            want_history: false,
            history: None,
            error_history: None,
            wallet_history: None,
            grants: None,
            holds: None,
            orders: None,
            stock: None,
            directory_counts: None,
            payment_config: None,
            creation_defaults: None,
            pending_subscriptions: None,
            reset_cards: None,
            reset_keys: None,
            weekly_keys: None,
            issue_keys: None,
            extend_keys: None,
            bulk_action_keys: None,
            mode,
            include_admins,
            source: id.to_string(),
            anchor: Sha256::digest(root.as_slice()).into(),
            cipher,
            mac: hmac::Key::new(hmac::HMAC_SHA256, key.as_slice()),
            key_index: easyapi::LegacyKeyIndex::from_root(&root),
            spool: tempfile::tempfile().context("cannot create private staging spool")?,
            rows: 0,
            related_counts: [0; 6],
            rate_counts: [0; super::access::INPUT_COUNT],
            route_count: None,
            allow_ungrouped: false,
            allow_errors: false,
            ticket_settings: (false, false, true, true),
        })
    }
    pub async fn check_anchor(&self, db: &mut SqliteConnection) -> Result<()> {
        let anchor: Vec<u8> =
            sqlx::query_scalar("SELECT fingerprint FROM session_key_anchor WHERE singleton=1")
                .fetch_one(db)
                .await
                .context("cannot verify target key anchor")?;
        ensure!(anchor == self.anchor, "target key does not match database");
        Ok(())
    }
    pub(super) fn write_document(&mut self, key: &str, bytes: &[u8]) -> Result<()> {
        self.write_frame(
            &format!("{key}:length"),
            &(bytes.len() as u64).to_be_bytes(),
        )?;
        for (part, chunk) in bytes.chunks(MAX_ROW).enumerate() {
            self.write_frame(&format!("{key}:{part}"), chunk)?;
        }
        Ok(())
    }
    pub(super) fn read_document(&mut self, key: &str) -> Result<Zeroizing<Vec<u8>>> {
        let length = self.read_frame(&format!("{key}:length"))?;
        let size = usize::try_from(u64::from_be_bytes(length.as_slice().try_into()?))?;
        let mut bytes = Zeroizing::new(Vec::new());
        for (part, start) in (0..size).step_by(MAX_ROW).enumerate() {
            let chunk = self.read_frame(&format!("{key}:{part}"))?;
            ensure!(
                chunk.len() == (size - start).min(MAX_ROW),
                "invalid document chunk size"
            );
            bytes.try_reserve(chunk.len())?;
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
    fn aad(&self, id: &str) -> String {
        format!("v1:{}:{id}", self.source)
    }
    pub(super) fn open_row(&self, id: &str, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let (n, body) = blob
            .split_at_checked(24)
            .ok_or_else(|| anyhow!("invalid staging envelope"))?;
        Ok(Zeroizing::new(
            self.cipher
                .decrypt(
                    XNonce::from_slice(n),
                    Payload {
                        aad: self.aad(id).as_bytes(),
                        msg: body,
                    },
                )
                .map_err(|_| anyhow!("staging envelope authentication failed"))?,
        ))
    }
    pub(super) fn seal(&self, id: &str, plain: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce).context("cannot generate staging nonce")?;
        let mut blob = nonce.to_vec();
        blob.extend(
            self.cipher
                .encrypt(
                    XNonce::from_slice(&nonce),
                    Payload {
                        msg: plain,
                        aad: self.aad(id).as_bytes(),
                    },
                )
                .map_err(|_| anyhow!("cannot encrypt staging record"))?,
        );
        Ok(blob)
    }
    pub(super) fn history_model(&self, value: &str) -> String {
        if easyapi::ops_log_redact::is_public_model(value) {
            return value.into();
        }
        // Keep distinct private identifiers stable across both archives and candidate reruns.
        let label = format!("EasyApi/legacy-probe-model/v1/{}/", self.source);
        format!(
            "[model:{}]",
            hex::encode(self.tag(label.as_bytes(), value.as_bytes()))
        )
    }

    pub(super) fn history_request_id(&self, field: &str, value: &str) -> String {
        if easyapi::ops_log_redact::field(field, value) == value {
            return value.to_owned();
        }
        let label = format!("EasyApi/legacy-ops-correlation/v1/{}/{field}/", self.source);
        format!(
            "[request:{}]",
            hex::encode(self.tag(label.as_bytes(), value.as_bytes()))
        )
    }
    pub(super) fn tag(&self, label: &[u8], body: &[u8]) -> Vec<u8> {
        let mut ctx = hmac::Context::with_key(&self.mac);
        ctx.update(label);
        ctx.update(body);
        ctx.sign().as_ref().to_vec()
    }

    pub async fn collect(
        &mut self,
        src: &mut PgConnection,
        key: Option<&LessSafeKey>,
        expected: u64,
    ) -> Result<()> {
        let mut cursor = None::<String>;
        loop {
            let rows:Vec<(String,Option<String>)>=sqlx::query_as("SELECT u.id::text, CASE WHEN octet_length(to_jsonb(u)::text)<=1048576 THEN to_jsonb(u)::text END FROM public.users u WHERE ($1::text IS NULL OR u.id>$1::text::uuid) ORDER BY u.id LIMIT 32").bind(&cursor).fetch_all(&mut *src).await.context("cannot read complete legacy user records")?;
            if rows.is_empty() {
                break;
            }
            for (id, raw) in rows {
                let raw =
                    Zeroizing::new(raw.context("legacy user record exceeds staging size bound")?);
                let plain = convert_record(&raw, key)?;
                let blob = self.seal(&id, &plain)?;
                // Fixed width UUID, size and ciphertext are the only data on disk.
                ensure!(id.len() == 36, "unsupported legacy user ID");
                self.spool.write_all(id.as_bytes())?;
                self.spool.write_all(&(blob.len() as u32).to_be_bytes())?;
                self.spool.write_all(&blob)?;
                cursor = Some(id);
                self.rows += 1;
            }
        }
        ensure!(self.rows == expected, "source snapshot count mismatch");
        Ok(())
    }
    pub async fn apply(
        &mut self,
        db: &mut SqliteConnection,
        expected: &std::collections::BTreeMap<&str, Amount>,
        mut rehearsal: Option<(&easyapi::Store, &mut SqliteConnection)>,
    ) -> Result<Stats> {
        ensure!(
            self.mode.is_rehearsal() == rehearsal.is_some(),
            "invalid rehearsal context"
        );
        let mut tx =
            if rehearsal.is_some() || matches!(self.mode, Mode::CheckUsers | Mode::CheckKeys) {
                db.begin().await
            } else {
                db.begin_with("BEGIN IMMEDIATE").await
            }
            .context("cannot open staging transaction")?;
        preflight::check_target(&mut tx).await?;
        self.check_anchor(&mut tx).await?;
        if let Some((_, copy)) = rehearsal.as_mut() {
            let restricted: bool = sqlx::query_scalar(
                "SELECT backend_mode_enabled FROM panel_settings WHERE singleton=1",
            )
            .fetch_one(&mut *tx)
            .await
            .context("cannot read target login policy")?;
            sqlx::query("UPDATE panel_settings SET backend_mode_enabled=? WHERE singleton=1")
                .bind(restricted)
                .execute(&mut **copy)
                .await
                .context("cannot set rehearsal login policy")?;
        }
        let prior: i64 =
            sqlx::query_scalar("SELECT count(*) FROM legacy_user_stage WHERE source_id=?")
                .bind(&self.source)
                .fetch_one(&mut *tx)
                .await
                .context("cannot inspect existing stage")?;
        let mut stats = Stats::default();
        let mut sums = [Amount::default(); 5];
        let mut seen = 0;
        self.spool.rewind()?;
        for _ in 0..self.rows {
            let mut id = [0; 36];
            let mut size = [0; 4];
            self.spool.read_exact(&mut id)?;
            self.spool.read_exact(&mut size)?;
            let size = u32::from_be_bytes(size) as usize;
            ensure!(size <= MAX_ROW + 40, "invalid spool frame");
            let mut blob = vec![0; size];
            self.spool.read_exact(&mut blob)?;
            let id = std::str::from_utf8(&id).context("invalid spool user ID")?;
            let plain = self.open_row(id, &blob)?;
            let row: Value = serde_json::from_slice(&plain).context("invalid staging row")?;
            ensure!(row["id"].as_str() == Some(id), "staging user ID mismatch");
            let email = row["email"].as_str().context("missing staged email")?;
            let active = row["deleted_at"].is_null();
            let email_tag =
                active.then(|| self.tag(b"email\0", email.to_ascii_lowercase().as_bytes()));
            let digest = self.tag(b"row\0", &plain);
            let live:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=? OR (? AND deleted_at IS NULL AND email=? COLLATE NOCASE))").bind(id).bind(active).bind(email).fetch_one(&mut *tx).await.context("cannot compare live identities")?;
            let existing:Option<Existing>=sqlx::query_as("SELECT source_id,digest,envelope,active_email_tag FROM legacy_user_stage WHERE user_id=?").bind(id).fetch_optional(&mut *tx).await.context("cannot compare staging identity")?;
            if let Some(old) = existing {
                if old.source_id == self.source {
                    seen += 1;
                }
                if !live
                    && old.source_id == self.source
                    && old.digest == digest
                    && old.active_email_tag == email_tag
                    && self.open_row(id, &old.envelope)?.as_slice() == plain.as_slice()
                {
                    if self.mode == Mode::Wallets {
                        openings::prepare(&mut tx, id, &row, &mut sums, &mut stats).await?;
                    } else if let Some((store, copy)) = rehearsal.as_mut() {
                        let pending = openings::pending(&mut tx, id).await?;
                        if let Some(wallet) = pending
                            && wallet == openings::from_source(&row)?
                        {
                            super::rehearsal::copy_user(store, copy, id, &row, &wallet, &mut sums)
                                .await?;
                            stats.inserted += 1;
                        } else {
                            stats.conflicts += 1;
                        }
                    } else if matches!(self.mode, Mode::Stage | Mode::CheckUsers) {
                        stats.unchanged += 1;
                    }
                } else {
                    stats.conflicts += 1;
                }
            } else if live || !matches!(self.mode, Mode::Stage | Mode::CheckUsers) {
                stats.conflicts += 1;
            } else if self.mode == Mode::CheckUsers {
                // The write path enforces this same unique index on INSERT. NULL
                // tags belong to archived users and can coexist.
                let taken: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM legacy_user_stage WHERE active_email_tag=?)",
                )
                .bind(&email_tag)
                .fetch_one(&mut *tx)
                .await
                .context("cannot check staged email ownership")?;
                if taken {
                    stats.conflicts += 1;
                } else {
                    stats.inserted += 1;
                }
            } else {
                let n=sqlx::query("INSERT INTO legacy_user_stage(source_id,user_id,active_email_tag,digest,envelope) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING").bind(&self.source).bind(id).bind(&email_tag).bind(digest).bind(blob).execute(&mut *tx).await.context("cannot write user stage")?.rows_affected();
                if n == 1 {
                    stats.inserted += 1;
                } else {
                    stats.conflicts += 1;
                }
            }
        }
        stats.conflicts += (prior - seen) as u64;
        if stats.conflicts == 0 {
            if self.mode.with_access()
                && let Some((_, copy)) = rehearsal.as_mut()
            {
                super::access::remove_install_defaults(copy).await?;
            }
            for &kind in Kind::for_mode(self.mode, self.want_history) {
                if matches!(kind, Kind::Key) {
                    self.apply_keys(
                        &mut tx,
                        &mut stats,
                        rehearsal.as_mut().map(|(s, c)| (*s, &mut **c)),
                    )
                    .await?;
                } else {
                    let projection = rehearsal
                        .as_mut()
                        .map(|(store, copy)| (*store, &mut **copy));
                    self.apply_related(&mut tx, kind, &mut stats, projection)
                        .await?;
                }
                if stats.conflicts > 0 {
                    break;
                }
            }
        }
        if stats.conflicts == 0
            && self.mode.with_access()
            && let Some((_, copy)) = rehearsal.as_mut()
        {
            self.copy_rate_inputs(copy).await?;
            if self.want_history {
                self.copy_routes(copy).await?;
            }
        }
        if (self.mode == Mode::Wallets || self.mode.is_rehearsal()) && stats.conflicts == 0 {
            ensure!(
                preflight::BUCKETS
                    .iter()
                    .zip(sums)
                    .all(|(k, n)| expected.get(k) == Some(&n)),
                "pending wallet totals differ from source; batch rolled back"
            );
        }
        if stats.conflicts != 0 {
            tx.rollback().await.context("cannot roll back user stage")?;
            if self.mode != Mode::CheckUsers {
                stats.inserted = 0;
            }
        } else {
            tx.commit().await.context("cannot commit user stage")?;
        }
        Ok(stats)
    }
}
#[derive(sqlx::FromRow)]
struct Existing {
    source_id: String,
    digest: Vec<u8>,
    envelope: Vec<u8>,
    active_email_tag: Option<Vec<u8>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn staging_preserves_the_full_fixed_point_amount() {
        let raw = r#"{"balance_notify_threshold":0.00000001,"recharge_balance":999999999999.99999999,"totp_enabled":false}"#;
        let plain = convert_record(raw, None).unwrap();
        let decoded: Value = serde_json::from_slice(&plain).unwrap();
        assert_eq!(
            decoded["recharge_balance"].to_string(),
            "999999999999.99999999"
        );
        assert!(decoded["balance_notify_threshold"].is_number());
    }
}
