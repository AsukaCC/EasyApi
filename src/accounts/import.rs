use super::{
    Error, Import, Result, crypto,
    dto::{PrivateFields, Row},
};
use crate::{
    Store,
    auth::{
        keys::Keys,
        scoped::{AdminCredential, ScopedPermission},
    },
    proxies,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::collections::HashSet;
mod capacity;
mod export_settings;
mod fallback;
mod groups;
mod legacy;
mod linked_shadow;
mod openai;

#[derive(Deserialize, Serialize)]
pub(super) struct Origin {
    source_id: uuid::Uuid,
    source_account_id: uuid::Uuid,
    sha256: String,
}
const INCONSISTENT_BINDING: Error = Error::ProxyFailure(
    axum::http::StatusCode::SERVICE_UNAVAILABLE,
    "MIGRATION_BINDING_INCONSISTENT",
    "The stored import receipt does not match the account binding",
);

#[derive(sqlx::FromRow)]
struct BoundAccount {
    payload_tag: Vec<u8>,
    outcome: String,
    deleted: bool,
    account_id: String,
    batch_id: Option<String>,
    row_index: Option<i64>,
}

impl BoundAccount {
    fn verified_outcome(&self, source: uuid::Uuid, account: uuid::Uuid) -> Result<Value> {
        let outcome: Value =
            serde_json::from_str(&self.outcome).map_err(|_| INCONSISTENT_BINDING)?;
        let binding = &outcome["migration_binding"];
        if binding["source_id"] != source.to_string()
            || binding["source_account_id"] != account.to_string()
            || binding["account_id"] != self.account_id
            || self.batch_id.is_none()
            || binding["batch_id"].as_str() != self.batch_id.as_deref()
            // A source-bound backup contains exactly one account, at index zero.
            || self.row_index != Some(0)
            || binding["row_index"].as_i64() != Some(0)
        {
            return Err(INCONSISTENT_BINDING);
        }
        Ok(outcome)
    }
}

impl Origin {
    async fn timestamps(
        &self,
        db: &mut SqliteConnection,
        usage_updated: Option<String>,
    ) -> Result<(Option<String>, Option<String>)> {
        let times: Option<(i64, Option<i64>)> = sqlx::query_as(
            "SELECT c.created_us,k.updated_us FROM legacy_account_creation_times c
             LEFT JOIN legacy_account_kinds k ON k.account_id=c.account_id
             WHERE c.account_id=? AND EXISTS(SELECT 1 FROM legacy_account_creation_manifest WHERE source_id=?)",
        )
        .bind(self.source_account_id.to_string())
        .bind(self.source_id.to_string())
        .fetch_optional(db)
        .await?;
        let Some((created, updated)) = times else {
            return Ok((None, usage_updated));
        };
        let stamp = |us| {
            chrono::DateTime::from_timestamp_micros(us)
                .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
                .ok_or(Error::Storage)
        };
        let updated = updated.map(stamp).transpose()?;
        if let (Some(account), Some(usage)) = (&updated, &usage_updated)
            && account != usage
        {
            return Err(Error::ProxyFailure(
                axum::http::StatusCode::CONFLICT,
                "MIGRATION_ACCOUNT_TIMESTAMP_CONFLICT",
                "Source account and usage snapshot timestamps differ",
            ));
        }
        Ok((Some(stamp(created)?), updated.or(usage_updated)))
    }

    async fn has_group_snapshot(&self, db: &mut SqliteConnection) -> Result<bool> {
        let source: Option<String> = sqlx::query_scalar(
            "SELECT source_id FROM legacy_account_group_manifest WHERE singleton=1",
        )
        .fetch_optional(db)
        .await?;
        match source {
            None => Ok(false),
            Some(source) if source == self.source_id.to_string() => Ok(true),
            Some(_) => Err(Error::ProxyFailure(
                axum::http::StatusCode::CONFLICT,
                "MIGRATION_SOURCE_MISMATCH",
                "Group snapshot does not match migration source",
            )),
        }
    }

    pub(super) fn verify(&self, raw: &str, count: usize) -> Result<()> {
        if count != 1 || self.sha256 != hex::encode(Sha256::digest(raw.as_bytes())) {
            return Err(Error::Bad(
                "Migration backup digest or account count mismatch",
            ));
        }
        Ok(())
    }
    async fn prior(
        &self,
        db: &mut SqliteConnection,
        payload: &[u8],
        legacy: &[u8],
        row: Option<&Value>,
    ) -> Result<Option<Value>> {
        let source: Option<String> = sqlx::query_scalar(
            "SELECT p.source_id FROM legacy_account_profit_manifest p WHERE p.singleton=1
             AND NOT EXISTS (SELECT 1 FROM legacy_account_creation_manifest c
                 WHERE c.source_id<>p.source_id OR NOT EXISTS
                    (SELECT 1 FROM legacy_account_creation_times t WHERE t.account_id=?))",
        )
        .bind(self.source_account_id.to_string())
        .fetch_optional(&mut *db)
        .await?;
        if source.as_deref() != Some(self.source_id.to_string().as_str()) {
            return Err(Error::ProxyFailure(
                axum::http::StatusCode::CONFLICT,
                "MIGRATION_SOURCE_MISMATCH",
                "Migration source does not match candidate",
            ));
        }
        let source_deleted: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legacy_account_deletions WHERE account_id=?)",
        )
        .bind(self.source_account_id.to_string())
        .fetch_one(&mut *db)
        .await?;
        if source_deleted {
            return Err(Error::ProxyFailure(
                axum::http::StatusCode::CONFLICT,
                "MIGRATION_SOURCE_ACCOUNT_DELETED",
                "The account was deleted in the source snapshot",
            ));
        }
        // Candidates made before 0388 have no source kind inventory. Preserve their
        // existing binding checks. New candidates inventory every source account.
        let mismatch: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legacy_account_kinds) AND NOT EXISTS(
                SELECT 1 FROM legacy_account_kinds WHERE account_id=? AND parent_account_id IS NULL
                AND platform=? AND account_type=?)",
        )
        .bind(self.source_account_id.to_string())
        .bind(row.and_then(|r| r["platform"].as_str()))
        .bind(row.and_then(|r| r["type"].as_str()))
        .fetch_one(&mut *db)
        .await?;
        if mismatch {
            return Err(Error::ProxyFailure(
                axum::http::StatusCode::CONFLICT,
                "MIGRATION_ACCOUNT_KIND_MISMATCH",
                "Source platform, account type or shadow status does not match this backup",
            ));
        }
        let prior: Option<BoundAccount> = sqlx::query_as(
            "SELECT b.payload_tag,b.outcome,a.deleted_at IS NOT NULL AS deleted,b.account_id,d.batch_id,d.row_index
             FROM account_import_origins b JOIN upstream_accounts a ON a.id=b.account_id
             LEFT JOIN upstream_account_data d ON d.account_id=b.account_id
             WHERE b.source_id=? AND b.source_account_id=?",
        )
        .bind(self.source_id.to_string())
        .bind(self.source_account_id.to_string())
        .fetch_optional(&mut *db)
        .await?;
        let Some(bound) = prior else {
            let archived: Option<(Option<String>,)> = sqlx::query_as(
                "SELECT d.operation_id FROM legacy_account_duplicate_manifest m
                 LEFT JOIN legacy_account_duplicates d ON d.account_id=? WHERE m.source_id=?",
            )
            .bind(self.source_account_id.to_string())
            .bind(self.source_id.to_string())
            .fetch_optional(&mut *db)
            .await?;
            if let Some((expected,)) = archived {
                let submitted = row
                    .and_then(|r| r["extra"]["duplicate_operation_id"].as_str())
                    .filter(|s| {
                        s.len() == 64
                            && s.bytes()
                                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
                    });
                if submitted != expected.as_deref() {
                    return Err(Error::ProxyFailure(
                        axum::http::StatusCode::CONFLICT,
                        "MIGRATION_DUPLICATE_CONFLICT",
                        "The account copy operation in the backup differs from the source snapshot",
                    ));
                }
            }
            return Ok(None);
        };
        if bound.deleted {
            return Err(Error::ProxyFailure(
                axum::http::StatusCode::CONFLICT,
                "MIGRATION_TARGET_DELETED",
                "The account bound to this migration source has been deleted",
            ));
        }
        if bound.payload_tag != payload {
            if bound.payload_tag != legacy {
                return Err(Error::ProxyFailure(
                    axum::http::StatusCode::CONFLICT,
                    "ACCOUNT_ALREADY_BOUND",
                    "Source account already bound to another import",
                ));
            }
            sqlx::query("UPDATE account_import_origins SET payload_tag=? WHERE source_id=? AND source_account_id=?")
                .bind(payload).bind(self.source_id.to_string()).bind(self.source_account_id.to_string()).execute(&mut *db).await?;
            // The legacy tag includes both source UUIDs and the verified file digest.
            sqlx::query("UPDATE account_import_receipts SET payload_tag=? WHERE payload_tag=?")
                .bind(payload)
                .bind(legacy)
                .execute(db)
                .await?;
        }
        let outcome = bound.verified_outcome(self.source_id, self.source_account_id)?;
        if outcome["errors"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
        {
            return Err(proxies::MIGRATION_PROXY_CONFLICT);
        }
        Ok(Some(outcome))
    }
}

pub(super) struct ImportTransaction<'a> {
    db: sqlx::Transaction<'static, sqlx::Sqlite>,
    operator: &'a AdminCredential,
    owner: String,
    go_actor: String,
    reclaim: Option<legacy::Reclaim>,
    input: Import,
    payload: Vec<u8>,
    legacy: Option<Vec<u8>>,
    request: Vec<u8>,
}

fn scoped_request(keys: &Keys, scope: Option<&str>, request: Vec<u8>) -> Vec<u8> {
    match scope {
        Some(scope) => crypto::tag(
            keys,
            b"scoped-account-import",
            &[scope.as_bytes(), b"\0", &request].concat(),
        ),
        None => request,
    }
}

fn payload_tags(
    keys: &Keys,
    input: &Import,
    proxies: &[proxies::Proxy],
) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let skip = input.skip_default_group_bind.unwrap_or(true);
    let confirm = input.confirm_existing_credentials;

    // The Vue multi-file importer generates a fresh exported_at on every submit.
    let mut bytes = serde_json::to_vec(&(proxies, &input.data.accounts, skip, confirm))
        .map_err(|_| Error::Storage)?;
    let origin = &input.migration_origin;
    Ok(if let Some(o) = origin {
        let end = bytes.len();
        serde_json::to_writer(&mut bytes, o).map_err(|_| Error::Storage)?;
        let legacy = crypto::tag(keys, b"payload", &bytes);
        bytes.truncate(end);
        bytes.extend_from_slice(o.source_id.as_bytes());
        bytes.extend_from_slice(o.source_account_id.as_bytes());
        (
            crypto::tag(keys, b"bound-account-import", &bytes),
            Some(legacy),
        )
    } else {
        (crypto::tag(keys, b"payload", &bytes), None)
    })
}

impl<'a> ImportTransaction<'a> {
    pub async fn begin(
        store: &Store,
        operator: &'a AdminCredential,
        mut input: Import,
        key: Option<&str>,
    ) -> axum::response::Result<Self> {
        let (payload, legacy) = payload_tags(&store.1, &input, &input.data.proxies)?;
        let previous_auto = if key.is_none()
            && let Some(rows) = input.previous_proxies.take()
        {
            let (old, _) = payload_tags(&store.1, &input, &rows)?;
            (old != payload).then(|| crypto::tag(&store.1, b"auto", &old))
        } else {
            None
        };
        // Keep the original account map, including extensions and key spelling, in the
        // native receipt identity. Source verification and business logic use Go field names.
        for account in &mut input.data.accounts {
            proxies::fold_backup_fields(account, proxies::ACCOUNT_FIELDS)?;
        }
        let request = key.map_or_else(
            || crypto::tag(&store.1, b"auto", &payload),
            |k| crypto::tag(&store.1, b"explicit", k.as_bytes()),
        );
        let mut db = store
            .0
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(Error::from)?;
        let (owner, key_scope) = match operator {
            AdminCredential::Unrestricted(proof) => {
                (Store::admin_on(&mut db, proof).await?.id, None)
            }
            AdminCredential::Key(key) => {
                let (owner, policy) = key.verified_policy(&mut db).await?;
                ScopedPermission::FullAccess.authorize_policy(&policy)?;
                (owner, Some(key.receipt_scope(&policy)?))
            }
        };
        if !crate::admin_compliance::accepted_on(&mut db, &owner)
            .await
            .map_err(Error::from)?
        {
            return Err(crate::admin_compliance::locked().into());
        }
        // Preserve historical receipt keys for sessions and the global admin key.
        // The fixed-width HMAC suffix makes the scoped input unambiguous.
        let go_actor = key_scope
            .clone()
            .unwrap_or_else(|| format!("admin:{owner}"));
        if !input.preflight && key.is_none() && !store.8.idempotency.observe_only {
            return Err(Error::ProxyFailure(
                axum::http::StatusCode::BAD_REQUEST,
                "IDEMPOTENCY_KEY_REQUIRED",
                "idempotency key is required",
            )
            .into());
        }
        let request = scoped_request(&store.1, key_scope.as_deref(), request);
        // Older imports ignored non-lowercase proxy fields. A live auto receipt under
        // that lossy identity cannot prove which endpoint the administrator submitted.
        if let Some(old) = previous_auto {
            let old = scoped_request(&store.1, key_scope.as_deref(), old);
            let ambiguous: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM account_import_receipts WHERE admin_id=? AND request_tag=? AND expires_at>unixepoch())",
            ).bind(&owner).bind(old).fetch_one(&mut *db).await.map_err(Error::from)?;
            if ambiguous {
                return Err(Error::Conflict.into());
            }
        }
        Ok(Self {
            db,
            operator,
            owner,
            go_actor,
            reclaim: None,
            input,
            payload,
            legacy,
            request,
        })
    }

    pub(super) async fn adopt_original_key(&mut self, store: &Store, original: &str) -> Result<()> {
        let scope = match self.operator {
            AdminCredential::Key(_) => Some(self.go_actor.as_str()),
            AdminCredential::Unrestricted(_) => None,
        };
        let old = scoped_request(
            &store.1,
            scope,
            crypto::tag(&store.1, b"explicit", original.as_bytes()),
        );
        // Never replace a second live receipt for the same normalized key.
        let tags: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT request_tag FROM account_import_receipts WHERE admin_id=? AND request_tag IN (?,?) AND expires_at>unixepoch()"
        ).bind(&self.owner).bind(&old).bind(&self.request).fetch_all(&mut *self.db).await?;
        if tags.len() > 1 {
            return Err(Error::Conflict);
        }
        if tags.first() == Some(&old) {
            sqlx::query("DELETE FROM account_import_receipts WHERE admin_id=? AND request_tag=? AND expires_at<=unixepoch()")
                .bind(&self.owner).bind(&self.request).execute(&mut *self.db).await?;
            sqlx::query("UPDATE account_import_receipts SET request_tag=? WHERE admin_id=? AND request_tag=?")
                .bind(&self.request).bind(&self.owner).bind(&old).execute(&mut *self.db).await?;
        }
        Ok(())
    }

    pub async fn submit(
        mut self,
        store: &Store,
        key: Option<&str>,
        raw: &str,
    ) -> Result<(Value, bool)> {
        if let Some(value) = self.replay_legacy(key, raw).await? {
            if self.input.preflight {
                self.db.rollback().await?;
                return Ok((bundle_preview(&value, true), false));
            }
            self.db.commit().await?;
            return Ok((value, true));
        }
        self.run(store).await
    }

    pub async fn run(self, store: &Store) -> Result<(Value, bool)> {
        let Self {
            go_actor: _,
            reclaim,
            db: mut tx,
            operator,
            owner,
            input,
            payload,
            legacy,
            request,
        } = self;
        let skip = input.skip_default_group_bind.unwrap_or(true);
        let confirm = input.confirm_existing_credentials;
        let origin = input.migration_origin;
        let mut data = input.data;
        sqlx::query("DELETE FROM account_import_receipts WHERE expires_at<=unixepoch()")
            .execute(&mut *tx)
            .await?;
        let cached:Option<(Vec<u8>,String)>=sqlx::query_as("SELECT payload_tag,outcome FROM account_import_receipts WHERE admin_id=? AND request_tag=?").bind(&owner).bind(&request).fetch_optional(&mut *tx).await?;
        let replay = if let Some((tag, out)) = cached {
            if tag != payload && Some(tag.as_slice()) != legacy.as_deref() {
                return Err(Error::Conflict);
            }
            let cached_outcome: Value = serde_json::from_str(&out).map_err(|_| Error::Storage)?;
            if let (Some(o), Some(old)) = (&origin, &legacy) {
                let bound = o
                    .prior(&mut tx, &payload, old, data.accounts.first())
                    .await?;
                if bound.as_ref() != Some(&cached_outcome) {
                    return Err(INCONSISTENT_BINDING);
                }
            }
            Some(cached_outcome)
        } else if let (Some(o), Some(old)) = (&origin, &legacy) {
            let prior = o
                .prior(&mut tx, &payload, old, data.accounts.first())
                .await?;
            if let Some(value) = &prior {
                save_receipt(
                    &mut tx,
                    &owner,
                    &request,
                    &payload,
                    value,
                    store.8.idempotency.default_ttl_seconds,
                )
                .await?;
            }
            prior
        } else {
            None
        };
        let source_route = match origin
            .as_ref()
            .filter(|_| replay.is_none() || input.preflight)
        {
            Some(origin) => fallback::SourceRoute::read(&mut tx, &store.1, origin).await?,
            None => fallback::SourceRoute::Unknown,
        };
        if let Some(mut value) = replay {
            let shadow = restore_requested_shadow(
                &mut tx,
                store,
                input.restore_linked_shadow,
                input.preflight,
                origin.as_ref(),
                &value,
            )
            .await?;
            if let Some(old) = reclaim {
                old.finish(&mut tx, &value, store.8.idempotency.default_ttl_seconds)
                    .await?;
            }
            if input.preflight {
                let summary = preflight_summary(
                    &mut tx,
                    &store.1,
                    &source_route,
                    origin.as_ref(),
                    true,
                    shadow,
                    &value,
                )
                .await?;
                tx.rollback().await?;
                return Ok((summary, false));
            }
            tx.commit().await?;
            let created_child = shadow
                .as_ref()
                .is_some_and(|child| child["already_bound"] == false);
            if let Some(shadow) = shadow {
                value["linked_shadow"] = shadow;
            }
            return Ok((value, !created_child));
        }
        let restore_groups = match &origin {
            Some(o) => o.has_group_snapshot(&mut tx).await?,
            None => false,
        };
        source_route.missing_backups(&store.1, &mut data.proxies)?;
        let mut probes = proxies::ImportProbes::for_account_file();
        let (mut out, failed) = proxies::import_rows(
            &mut tx,
            &store.1,
            data.proxies,
            &mut probes,
            origin.is_some(),
        )
        .await?;
        let mut ctx = Batch {
            keys: &store.1,
            id: uuid::Uuid::now_v7().to_string(),
            origin: origin.as_ref(),
            source_route,
            failed,
            skip: skip || restore_groups,
            privacy_ids: Vec::new(),
            confirm,
        };
        for (i, mut v) in data.accounts.into_iter().enumerate() {
            if v.is_null() {
                v = json!({});
            }
            if let Some(o) = &origin {
                export_settings::restore_missing(&mut tx, &o.source_account_id.to_string(), &mut v)
                    .await?;
            }
            let outcome = match serde_json::from_value::<Row>(v) {
                Ok(row) => ctx.insert(&mut tx, i, row).await?,
                Err(_) => Err("invalid account field type or missing required field".into()),
            };
            match outcome {
                Ok(()) => out.account_created += 1,
                Err(message) => {
                    out.account_failed += 1;
                    out.errors.push(
                        json!({"kind":"account","name":format!("#{}",i+1),"message":message}),
                    );
                }
            }
        }
        if origin.is_some() && (out.account_created != 1 || out.proxy_failed != 0) {
            return Err(Error::Bad("Migration account import failed"));
        }
        let mut outcome = serde_json::to_value(out).map_err(|_| Error::Storage)?;
        if let Some(o) = &origin {
            let account: String = sqlx::query_scalar(
                "SELECT account_id FROM upstream_account_data WHERE batch_id=? AND row_index=0",
            )
            .bind(&ctx.id)
            .fetch_one(&mut *tx)
            .await?;
            export_settings::verify_new(&mut tx, &o.source_account_id.to_string(), &account)
                .await?;
            if restore_groups {
                groups::restore(&mut tx, o.source_account_id, &account).await?;
            }
            super::profit_settings::import_archived(
                &mut tx,
                &o.source_account_id.to_string(),
                &account,
            )
            .await?;
            super::scheduled_tests::legacy::bind(
                &mut tx,
                o.source_id,
                o.source_account_id,
                &account,
            )
            .await?;
            outcome["migration_binding"] = json!({"source_id":o.source_id,"source_account_id":o.source_account_id,"account_id":account,"batch_id":ctx.id,"row_index":0});
            let restored_rounds: Option<i64> = sqlx::query_scalar(
                "INSERT INTO antigravity_internal_errors(account_id,rounds,expires_ms)
                 SELECT ?1,r.rounds,r.expires_ms FROM legacy_antigravity_internal_errors r
                 JOIN upstream_accounts a ON a.id=?1 AND a.platform='antigravity' AND a.account_type='oauth'
                 JOIN legacy_account_creation_manifest m ON m.singleton=1 AND m.source_id=?3
                 WHERE r.account_id=?2 AND r.expires_ms>CAST(round(unixepoch('subsec')*1000) AS INTEGER)
                 RETURNING rounds")
                .bind(&account).bind(o.source_account_id.to_string()).bind(o.source_id.to_string()).fetch_optional(&mut *tx).await?;
            if let Some(rounds) = restored_rounds {
                outcome["migration_binding"]["antigravity_internal_error_rounds"] = rounds.into();
            }
            if let Some(restored) = capacity::restore(&mut tx, o, &account).await? {
                outcome["migration_binding"]["anthropic_capacity"] = restored;
            }
            sqlx::query("INSERT INTO account_import_origins(source_id,source_account_id,account_id,payload_tag,outcome) VALUES(?,?,?,?,?)")
            .bind(o.source_id.to_string()).bind(o.source_account_id.to_string()).bind(account).bind(&payload).bind(outcome.to_string()).execute(&mut *tx).await?;
        }
        save_receipt(
            &mut tx,
            &owner,
            &request,
            &payload,
            &outcome,
            store.8.idempotency.default_ttl_seconds,
        )
        .await?;
        let shadow = restore_requested_shadow(
            &mut tx,
            store,
            input.restore_linked_shadow,
            input.preflight,
            origin.as_ref(),
            &outcome,
        )
        .await?;
        if let Some(old) = reclaim {
            old.finish(&mut tx, &outcome, store.8.idempotency.default_ttl_seconds)
                .await?;
        }
        if input.preflight {
            // Include receipt writes and binding triggers in the rehearsal. Network probes
            // are dispatched only by the real import, after a successful commit.
            let summary = preflight_summary(
                &mut tx,
                &store.1,
                &ctx.source_route,
                origin.as_ref(),
                false,
                shadow,
                &outcome,
            )
            .await?;
            tx.rollback().await?;
            return Ok((summary, false));
        }
        let operator = operator.clone();
        let privacy_ids = ctx.privacy_ids;
        probes
            .commit(tx, store, move |store| {
                super::privacy::after_create(store.clone(), operator, privacy_ids, None);
            })
            .await?;
        if let Some(shadow) = shadow {
            outcome["linked_shadow"] = shadow;
        }
        Ok((outcome, false))
    }
}

#[cfg(test)]
pub(in crate::accounts) fn fixture_operator() -> AdminCredential {
    let claims = serde_json::from_value(json!({"user_id":"admin","role":"admin",
        "email":"admin@example.test","sid":"fixture","token_version":0,"iat":0,"nbf":0,"exp":4102444800_u64})).unwrap();
    AdminCredential::Unrestricted(crate::auth::AdminProof::Session(claims))
}

async fn restore_requested_shadow(
    db: &mut SqliteConnection,
    store: &Store,
    requested: bool,
    preflight: bool,
    origin: Option<&Origin>,
    outcome: &Value,
) -> Result<Option<Value>> {
    if !requested {
        return Ok(None);
    }
    let origin = origin.ok_or(Error::Bad(
        "Linked shadow restore requires migration origin",
    ))?;
    let parent = outcome["migration_binding"]["account_id"]
        .as_str()
        .ok_or(INCONSISTENT_BINDING)?;
    // null explicitly reports a source parent with no active child.
    Ok(Some(
        linked_shadow::restore(db, store, origin, parent, preflight)
            .await?
            .unwrap_or(Value::Null),
    ))
}

fn bundle_preview(result: &Value, would_replay: bool) -> Value {
    json!({"preflight": true, "would_replay": would_replay, "result": result})
}

async fn preflight_summary(
    db: &mut SqliteConnection,
    keys: &Keys,
    route: &fallback::SourceRoute,
    origin: Option<&Origin>,
    already_bound: bool,
    shadow: Option<Value>,
    outcome: &Value,
) -> Result<Value> {
    let Some(origin) = origin else {
        return Ok(bundle_preview(outcome, already_bound));
    };
    let mut summary = json!({"preflight":true, "source_id":origin.source_id,
        "source_account_id":origin.source_account_id, "already_bound":already_bound});
    let has_groups = origin.has_group_snapshot(db).await?;
    let target = outcome["migration_binding"]["account_id"]
        .as_str()
        .ok_or(INCONSISTENT_BINDING)?;
    if let Some(checks) = route.audit(db, keys, target).await? {
        summary["proxy_routes"] = checks;
    }
    let source = origin.source_account_id.to_string();
    if let Some(fields) = export_settings::differences(db, &source, target).await? {
        summary["export_setting_differences"] = json!(fields);
    }
    if has_groups {
        summary["group_memberships"] = json!(groups::audit(db, &source, target).await?);
    }
    if let Some(mut child) = shadow {
        if child.is_object() {
            let source = child["source_account_id"]
                .as_str()
                .ok_or(INCONSISTENT_BINDING)?;
            let target = child["account_id"].as_str().ok_or(INCONSISTENT_BINDING)?;
            let fields = export_settings::differences(db, source, target).await?;
            if has_groups {
                child["group_memberships"] = json!(groups::audit(db, source, target).await?);
            }
            if let Some(fields) = fields {
                child["export_setting_differences"] = json!(fields);
            }
        }
        if child["already_bound"] == false
            && let Some(obj) = child.as_object_mut()
        {
            obj.remove("account_id");
        }
        summary["linked_shadow"] = child;
    }
    if let Some(rounds) = outcome["migration_binding"].get("antigravity_internal_error_rounds") {
        summary["antigravity_internal_error_rounds"] = rounds.clone();
    }
    if let Some(capacity) = outcome["migration_binding"].get("anthropic_capacity") {
        summary["anthropic_capacity"] = capacity.clone();
    }
    Ok(summary)
}

fn receipt_expiry(ttl_seconds: i64) -> i64 {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .timestamp()
        .saturating_add(ttl_seconds)
}

async fn save_receipt(
    db: &mut SqliteConnection,
    owner: &str,
    request: &[u8],
    payload: &[u8],
    outcome: &Value,
    ttl_seconds: i64,
) -> Result<()> {
    sqlx::query("INSERT INTO account_import_receipts(admin_id,request_tag,payload_tag,outcome,expires_at) VALUES(?,?,?,?,?)")
        .bind(owner)
        .bind(request)
        .bind(payload)
        .bind(outcome.to_string())
        .bind(receipt_expiry(ttl_seconds))
        .execute(db)
        .await?;
    Ok(())
}

struct Batch<'a> {
    keys: &'a Keys,
    id: String,
    origin: Option<&'a Origin>,
    source_route: fallback::SourceRoute,
    failed: HashSet<Vec<u8>>,
    privacy_ids: Vec<String>,
    skip: bool,
    confirm: bool,
}
impl Batch<'_> {
    // Only validation errors are recoverable per row. SQL or AEAD failures abort the entire batch.
    async fn insert(
        &mut self,
        db: &mut SqliteConnection,
        index: usize,
        mut row: Row,
    ) -> Result<std::result::Result<(), String>> {
        if let Some(origin) = self.origin {
            super::source_snapshot::restore(
                db,
                self.keys,
                origin.source_id,
                origin.source_account_id,
                &mut row,
            )
            .await?;
        }
        let rate = match row.prepare(self.origin.is_some()) {
            Ok(n) => n,
            Err(msg) => return Ok(Err(msg.into())),
        };
        let proxy = match row.proxy_key.as_deref().filter(|s| !s.is_empty()) {
            Some(raw) => match proxies::resolve_ref(db, self.keys, raw, &self.failed).await? {
                Some(id) => Some(id),
                None => return Ok(Err("proxy_key not found or ambiguous".into())),
            },
            None => None,
        };
        let credential_tag = |row: &Row| {
            crypto::credential_tag(self.keys, &row.platform, &row.kind, &row.credentials)
        };
        let original = credential_tag(&row)?;
        let enriched = if openai::enrich(&mut row) {
            Some(credential_tag(&row)?)
        } else {
            None
        };
        let login_changed = match super::login_records::normalize(&mut row.credentials) {
            Ok(changed) => changed,
            Err(Error::ProxyFailure(_, _, message)) => return Ok(Err(message.into())),
            Err(error) => return Err(error),
        };
        let normalized = if login_changed {
            Some(credential_tag(&row)?)
        } else {
            None
        };
        // Older imports indexed credentials before OAuth enrichment or before TOTP normalization.
        let before_headers = normalized
            .as_ref()
            .or(enriched.as_ref())
            .unwrap_or(&original);
        let headers = match super::header_overrides::normalize(&mut row.credentials) {
            Ok(true) => Some(credential_tag(&row)?),
            Ok(false) => None,
            Err(message) => return Ok(Err(message.into())),
        };
        let before_rules = headers.as_ref().unwrap_or(before_headers);
        let rules = match super::opencode::normalize(&mut row.credentials) {
            Ok(true) => Some(credential_tag(&row)?),
            Ok(false) => None,
            Err(message) => return Ok(Err(message)),
        };
        if row.platform == "opencode_go"
            && let Err(message) = super::opencode::validate(&row.kind, &row.credentials)
        {
            return Ok(Err(message.into()));
        }
        let before_forwarding = rules.as_ref().unwrap_or(before_rules);
        let forwarding =
            match super::model_forwarding::normalize(&row.platform, &mut row.credentials) {
                Ok(true) => Some(credential_tag(&row)?),
                Ok(false) => None,
                Err(message) => return Ok(Err(message.into())),
            };
        let cred = forwarding.as_ref().unwrap_or(before_forwarding);
        if !self.confirm && sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT 1 FROM upstream_account_data d JOIN upstream_accounts a ON a.id=d.account_id
             WHERE a.deleted_at IS NULL AND d.credential_tag IN (?,?,?,?,?,?) AND d.batch_id<>?)")
            .bind(cred).bind(&original).bind(enriched.as_deref()).bind(normalized.as_deref()).bind(headers.as_deref()).bind(rules.as_deref()).bind(&self.id).fetch_one(&mut *db).await? {
            return Ok(Err("matching credentials already imported; review before setting confirm_existing_credentials".into()));
        }
        if self.origin.is_none() {
            if let Some(extra) = &mut row.extra {
                match super::quota::prepare(extra, std::time::SystemTime::now().into()) {
                    Ok(()) => {}
                    Err(Error::Bad(message)) => return Ok(Err(message.into())),
                    Err(error) => return Err(error),
                }
            }
            row.concurrency = super::protection::prepare_new(
                &row.platform,
                &row.kind,
                &mut row.extra,
                row.concurrency,
            )?;
        }
        let id = uuid::Uuid::now_v7().to_string();
        let (error_message, temp_unschedulable_reason) = match self.origin {
            Some(o) => {
                super::legacy_reasons::read(db, self.keys, o.source_id, o.source_account_id).await?
            }
            None => Default::default(),
        };
        let (source_created, source_updated) = match self.origin {
            Some(o) => {
                super::billing_probe::legacy::restore(
                    db,
                    self.keys,
                    o.source_id,
                    o.source_account_id,
                    &mut row,
                    rate,
                    proxy.as_deref(),
                )
                .await?;
                let usage_updated = super::ollama::legacy::restore(
                    db,
                    self.keys,
                    o.source_id,
                    o.source_account_id,
                    &mut row,
                    proxy.as_deref(),
                )
                .await?;
                o.timestamps(db, usage_updated).await?
            }
            None => (None, None),
        };
        let fallback_origin = self
            .source_route
            .resolve_origin(db, self.keys, proxy.as_deref())
            .await?;
        let private = PrivateFields {
            error_message,
            temp_unschedulable_reason,
            credentials: row.credentials,
            extra: row.extra,
            notes: row.notes,
        };
        let envelope = crypto::seal(self.keys, &id, &private)?;
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id,proxy_fallback_origin_id) VALUES(?,?,?,?,?,?)").bind(&id).bind(row.name).bind(&row.platform).bind(&row.kind).bind(proxy).bind(fallback_origin).execute(&mut *db).await?;
        let updated: String = sqlx::query_scalar(
            "INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,
             concurrency,priority,rate_units,expires_at,auto_pause,created_at,updated_at)
             VALUES(?,?,?,?,?,?,?,?,?,?,coalesce(?,strftime('%Y-%m-%dT%H:%M:%fZ','now')),
             coalesce(?,strftime('%Y-%m-%dT%H:%M:%fZ','now'))) RETURNING updated_at",
        ).bind(&id).bind(envelope).bind(cred).bind(&self.id).bind(index as i64)
        .bind(row.concurrency).bind(row.priority).bind(rate).bind(row.expires_at)
        .bind(row.auto_pause_on_expired.unwrap_or(true)).bind(source_created).bind(source_updated)
        .fetch_one(&mut *db).await?;
        super::weekly::save(db, &id, private.extra.as_ref(), &updated).await?;
        let tier = super::tiers::resolve(&row.platform, &private, &updated);
        sqlx::query("UPDATE upstream_account_data SET subscription_tier=?,opencode_usage_group=?,ollama_usage_group=? WHERE account_id=?")
            .bind(tier)
            .bind(super::opencode::usage::group(self.keys,&row.platform,&row.kind,&private.credentials))
            .bind(super::ollama::group(self.keys,&row.platform,&row.kind,&private.credentials))
            .bind(&id)
            .execute(&mut *db)
            .await?;
        super::record_change(db, &id).await?;
        if !self.skip {
            let groups = super::bulk_groups::default_group(db, &row.platform).await?;
            if !groups.is_empty() {
                super::bulk_groups::replace_on(db, &id, &groups).await?;
            }
        }
        if self.origin.is_none() && row.kind == "oauth" && super::managed_platform(&row.platform) {
            self.privacy_ids.push(id);
        }
        Ok(Ok(()))
    }
}
