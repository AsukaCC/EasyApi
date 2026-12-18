//! Retain the original expiry of a sideband identity across cutover.
use super::super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Connection;
use std::{path::Path, time::SystemTime};

const RETENTION_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Default, Serialize)]
pub(super) struct Counts {
    invalid_call_id: u64,
    invalid_window: u64,
    missing_entry_group: u64,
    unavailable_target_binding: u64,
    staged: u64,
    expired_before_install: u64,
    installed: u64,
    installed_after_key_group_change: u64,
}

#[derive(Clone, Copy, Default, Serialize)]
pub(super) struct RecoveryCounts {
    staged: u64,
    installed: u64,
    installed_before_media_deadline: u64,
    installed_without_control_mapping: u64,
    installed_with_zero_actual_cost: u64,
    released_memberships: u64,
}

#[derive(Serialize, Deserialize)]
struct LeaseRelease<'a> {
    account: &'a str,
    user: &'a str,
    key: &'a str,
    lease_hash: [u8; 32],
    source_closed: bool,
}

#[derive(Default, Serialize, sqlx::FromRow)]
pub(super) struct LeaseSummary {
    mappings_without_slot: i64,
    mappings_with_expired_slot: i64,
    mappings_with_current_slot: i64,
}

#[derive(Default, Serialize, sqlx::FromRow)]
pub(super) struct SourceControllers {
    pending: i64,
    observer: i64,
    proxy: i64,
    closed: i64,
}

#[derive(Serialize, Deserialize)]
struct Record<'a> {
    hash: &'a str,
    source_controller: &'a str,
    user_id: &'a str,
    key_id: &'a str,
    group_id: Option<&'a str>,
    created_ms: i64,
    expires_ms: i64,
    closed_ms: Option<i64>,
    ended_mapping_until_ms: Option<i64>,
    source_mapping_until_ms: Option<i64>,
    source_account_id: Option<&'a str>,
    source_lease_hash: Option<Vec<u8>>,
    source_lease_until_ms: Option<i64>,
    closed_on_cutover: bool,
}

impl Record<'_> {
    // The ingress group was frozen when the call began. Moving the same key to
    // another group changes control access, but does not release its user slot.
    async fn install(&self, db: &mut sqlx::SqliteConnection) -> Result<Option<bool>> {
        let hash = hex::decode(self.hash)?;
        let moved = sqlx::query_scalar(
                "INSERT INTO live_call_identities
                (call_hash,user_id,key_id,group_id,created_ms,expires_ms,closed_ms,ended_mapping_until_ms,
                 source_mapping_until_ms,source_account_id,source_lease_hash,source_lease_until_ms,source_controller)
                SELECT ?,u.id,k.id,g.id,?,?,?,?,?,?,?,?,? FROM personal_keys k
                JOIN users u ON k.user_id=u.id CROSS JOIN groups g
                WHERE k.id=? AND u.id=? AND g.id=?
                  AND (? IS NOT NULL OR (k.deleted_at IS NULL AND u.deleted_at IS NULL AND g.deleted_at IS NULL))
                RETURNING group_id IS NOT (SELECT group_id FROM personal_keys WHERE id=live_call_identities.key_id)",
            )
            .bind(&hash)
            .bind(self.created_ms)
            .bind(self.expires_ms)
            .bind(self.closed_ms)
            .bind(self.ended_mapping_until_ms)
            .bind(self.source_mapping_until_ms)
            .bind(self.source_account_id)
            .bind(self.source_lease_hash.as_deref())
            .bind(self.source_lease_until_ms)
            .bind(self.source_controller)
            .bind(self.key_id)
            .bind(self.user_id)
            .bind(self.group_id)
            .bind(self.closed_ms)
            .fetch_optional(&mut *db)
            .await?;
        if moved.is_some() {
            let matches: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM live_call_identities WHERE call_hash=? AND user_id=?
                 AND key_id=? AND group_id=? AND created_ms=? AND expires_ms=?
                 AND closed_ms IS ? AND ended_mapping_until_ms IS ? AND source_mapping_until_ms IS ?
                 AND source_account_id IS ? AND source_lease_hash IS ? AND source_lease_until_ms IS ?
                 AND source_controller=?)",
            )
            .bind(hash).bind(self.user_id).bind(self.key_id).bind(self.group_id)
            .bind(self.created_ms).bind(self.expires_ms).bind(self.closed_ms)
            .bind(self.ended_mapping_until_ms).bind(self.source_mapping_until_ms)
            .bind(self.source_account_id).bind(self.source_lease_hash.as_deref())
            .bind(self.source_lease_until_ms).bind(self.source_controller).fetch_one(db).await?;
            ensure!(matches, "Live identity or lease readback differs");
        }
        Ok(moved)
    }

    async fn install_retained(
        &self,
        db: &mut sqlx::SqliteConnection,
        counts: &mut Counts,
    ) -> Result<bool> {
        let now = i64::try_from(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_millis(),
        )?;
        if self
            .closed_ms
            .is_some_and(|closed| closed <= now - RETENTION_MS)
            || self
                .ended_mapping_until_ms
                .or(self.source_mapping_until_ms)
                .is_some_and(|until| until <= now)
        {
            counts.expired_before_install += 1;
        } else if let Some(changed_group) = self.install(db).await? {
            counts.installed += 1;
            counts.installed_after_key_group_change += u64::from(changed_group);
            return Ok(true);
        } else {
            counts.unavailable_target_binding += 1;
        }
        Ok(false)
    }
}

pub(super) struct ControlSample<'a> {
    pub call_id: Option<&'a [u8]>,
    pub owner: Option<&'a [u8]>,
    pub ttl_ms: i64,
    pub slot: Option<(&'a [u8], i64)>,
    pub lease: Option<&'a [u8]>,
    pub pending: Option<serde_json::Value>,
}

// The history import preserves exact PostgreSQL numeric text, including nullable overrides.
#[derive(Serialize, Deserialize)]
pub(super) struct UsagePricing<'a> {
    pub user_rate: &'a str,
    pub account_rate: Option<&'a str>,
    pub account_stats_cost: Option<&'a str>,
    pub account_points: &'a str,
}

#[derive(sqlx::FromRow)]
struct CandidateCharges {
    component_costs: String,
    base_cost: String,
    actual_cost: String,
    user_rate: Option<String>,
    account_rate: Option<String>,
    account_stats_cost: Option<String>,
    account_points: Option<String>,
}

fn same_decimal(source: Option<&str>, candidate: Option<&str>) -> Result<bool> {
    use bigdecimal::BigDecimal;
    match (source, candidate) {
        (None, None) => Ok(true),
        (Some(a), Some(b)) => Ok(a.parse::<BigDecimal>()? == b.parse::<BigDecimal>()?),
        _ => Ok(false),
    }
}

// Kept only in the encrypted staging stream. The target must contain the
// same log and billing identity before an interrupted close can release slots.
#[derive(Serialize, Deserialize)]
pub(super) struct Receipt<'a> {
    pub usage_id: &'a str,
    pub account: &'a str,
    pub billing_group: &'a str,
    pub subscription: Option<&'a str>,
    pub billing_type: i64,
    pub model: &'a str,
    pub inbound: Option<&'a str>,
    pub fingerprint: &'a str,
    pub duration_ms: i64,
    pub usage_us: i64,
    pub requested_model: Option<&'a str>,
    pub upstream_model: Option<&'a str>,
    #[serde(borrow)]
    pub pricing: UsagePricing<'a>,
    pub base_cost: &'a str,
    pub paid_cost: &'a str,
}

impl Receipt<'_> {
    async fn close_without_mapping(
        &self,
        db: &mut sqlx::SqliteConnection,
        source: &str,
        call: &Record<'_>,
    ) -> Result<()> {
        let hash = hex::decode(call.hash)?;
        let closed = call.closed_ms.context("missing Live close time")?;
        sqlx::query("INSERT INTO live_unmapped_closures(source_id,call_hash,usage_id,user_id,key_id,source_account_id,entry_group_id,closed_ms)
            VALUES(?,?,?,?,?,?,?,?)")
            .bind(source).bind(&hash).bind(self.usage_id).bind(call.user_id).bind(call.key_id)
            .bind(self.account).bind(call.group_id).bind(closed).execute(&mut *db).await?;
        let saved:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM live_unmapped_closures WHERE source_id=? AND call_hash=? AND usage_id=?
            AND user_id=? AND key_id=? AND source_account_id=? AND entry_group_id IS ? AND closed_ms=?)")
            .bind(source).bind(hash).bind(self.usage_id).bind(call.user_id).bind(call.key_id)
            .bind(self.account).bind(call.group_id).bind(closed).fetch_one(db).await?;
        ensure!(saved, "Live terminal closure readback differs");
        Ok(())
    }

    async fn verify(
        &self,
        db: &mut sqlx::SqliteConnection,
        store: &easyapi::Store,
        source: &str,
        call: &Record<'_>,
    ) -> Result<bigdecimal::BigDecimal> {
        let charges: Option<CandidateCharges> = sqlx::query_as(
            "SELECT u.base_cost,u.actual_cost,u.doc->'rate_multiplier' AS user_rate,
                    json_array(u.doc->'input_cost',u.doc->'output_cost',u.doc->'cache_creation_cost',
                        u.doc->'cache_read_cost',u.doc->'image_input_cost',u.doc->'image_output_cost') AS component_costs,
                    nullif(u.admin_doc->'account_rate_multiplier','null') AS account_rate,
                    nullif(u.admin_doc->'account_stats_cost','null') AS account_stats_cost,
                    u.doc->'account_billed_points' AS account_points
             FROM legacy_usage_history u
             JOIN usage_billing_keys k ON k.key_id=u.key_id AND k.source=? AND k.request_tag=? AND k.fingerprint=?
             WHERE NOT EXISTS(SELECT 1 FROM usage_billing_keys other
                WHERE other.request_tag=k.request_tag AND other.key_id<>k.key_id)
               AND NOT EXISTS(SELECT 1 FROM legacy_live_request_usage other
                WHERE other.request_id=u.doc->>'request_id' AND other.id<>u.id
                AND (other.key_id=u.key_id OR other.raw_kind=5))
               AND u.id=? AND u.raw_kind=5 AND u.kind='live' AND u.key_id=? AND u.user_id=? AND u.doc->>'account_id'=?
               AND u.doc->>'request_id'=? AND u.doc->>'session_id'=? AND u.duration_ms=? AND u.measured_us=? AND u.original_requested_model IS ? AND u.upstream_model IS ?
               AND u.group_id=? AND u.doc->>'subscription_id' IS ? AND u.billing_type=? AND u.raw_model=?
               AND u.doc->>'inbound_endpoint' IS ? AND u.admin_doc->>'upstream_endpoint'='/backend-api/codex/realtime/calls'
               AND u.video_meter IS NULL AND u.input_tokens=0 AND u.output_tokens=0 AND u.cache_create=0 AND u.cache_read=0
               AND u.doc->>'cache_creation_5m_tokens'=0 AND u.doc->>'cache_creation_1h_tokens'=0
               AND u.doc->>'cache_creation_30m_tokens'=0 AND u.doc->>'cache_creation_12h_tokens'=0
               AND u.doc->>'image_count'=0 AND u.doc->>'image_input_tokens'=0 AND u.doc->>'image_output_tokens'=0"
        )
        .bind(source)
        .bind(store.billing_request_tag(call.hash))
        .bind(store.legacy_billing_fingerprint(self.fingerprint))
        .bind(self.usage_id)
        .bind(call.key_id)
        .bind(call.user_id)
        .bind(self.account)
        .bind(call.hash)
        .bind(call.hash)
        .bind(self.duration_ms)
        .bind(self.usage_us).bind(self.requested_model).bind(self.upstream_model)
        .bind(self.billing_group).bind(self.subscription).bind(self.billing_type)
        .bind(self.model).bind(self.inbound)
        .fetch_optional(db)
        .await?;
        let charges =
            charges.context("candidate lacks matching Live usage and billing identity")?;
        ensure!(
            same_decimal(Some(self.pricing.user_rate), charges.user_rate.as_deref())?
                && same_decimal(self.pricing.account_rate, charges.account_rate.as_deref())?
                && same_decimal(
                    self.pricing.account_stats_cost,
                    charges.account_stats_cost.as_deref()
                )?
                && same_decimal(
                    Some(self.pricing.account_points),
                    charges.account_points.as_deref()
                )?,
            "candidate Live pricing differs from source receipt"
        );
        // Both fixed audio-pricing paths put the charge in the total and actual
        // amounts only. Read JSON decimals without converting them through REAL.
        let components: [serde_json::Number; 6] = serde_json::from_str(&charges.component_costs)
            .context("invalid Live token or image cost")?;
        for cost in components {
            ensure!(
                cost.as_str().parse::<bigdecimal::BigDecimal>()? == 0,
                "unexpected Live token or image cost"
            );
        }
        let paid: bigdecimal::BigDecimal = charges.actual_cost.parse()?;
        ensure!(
            paid == self.paid_cost.parse::<bigdecimal::BigDecimal>()?
                && charges.base_cost.parse::<bigdecimal::BigDecimal>()?
                    == self.base_cost.parse::<bigdecimal::BigDecimal>()?,
            "candidate Live usage amount differs from source receipt"
        );
        Ok(paid)
    }
}

#[derive(Serialize, Deserialize)]
struct Frame<'a> {
    #[serde(borrow)]
    control: Option<Record<'a>>,
    #[serde(borrow)]
    receipt: Option<Receipt<'a>>,
    #[serde(borrow)]
    release: Option<LeaseRelease<'a>>,
    pending: Option<serde_json::Value>,
}

impl super::Audit {
    pub(super) fn collect_identity(
        &mut self,
        stage: &mut Stage,
        identity: &super::Identity<'_>,
        mut sample: ControlSample<'_>,
        now_ms: i64,
        receipt: Option<Receipt<'_>>,
    ) -> Result<()> {
        let valid_hash = sample
            .call_id
            .filter(|id| !id.is_empty())
            .is_some_and(|id| hex::encode(Sha256::digest(id)) == identity.hash);
        // A receipt joined on the Redis key's digest cannot establish that a
        // damaged mapping describes that call. Preserve the sealed inputs for
        // reconciliation without authorizing a close, release or price quote.
        let billed = receipt.is_some() && valid_hash;
        let mut pending = sample.pending.take();
        if let Some(input) = &mut pending {
            input["source_evidence"]["call_id_matches_hash"] = valid_hash.into();
            if !valid_hash {
                input["receipt_state"] = "unknown".into();
                self.pending_with_unverified_call_id += 1;
            }
            input["source_evidence"]["terminal_receipt_matched"] = billed.into();
        }
        let (control, release) = self.control_record(identity, &sample, now_ms, billed, valid_hash);
        if control.is_none() && release.is_none() && pending.is_none() {
            return Ok(());
        }
        if control.as_ref().is_some_and(|row| row.closed_on_cutover) {
            ensure!(
                pending
                    .as_ref()
                    .and_then(|input| input["receipt_state"].as_str())
                    == Some("observed"),
                "Live closure lacks source billing evidence"
            );
        } else if let Some(input) = &pending {
            self.pending_billing_inputs.observe(input)?;
            self.source_billed_awaiting_close += u64::from(billed);
        }
        let frame = zeroize::Zeroizing::new(serde_json::to_vec(&Frame {
            receipt: receipt.filter(|_| control.as_ref().is_some_and(|row| row.closed_on_cutover)),
            control,
            release,
            pending,
        })?);
        stage.write_frame(&format!("live-identity:{}", self.identity_frames), &frame)?;
        self.identity_frames += 1;
        Ok(())
    }

    fn control_record<'a>(
        &mut self,
        identity: &super::Identity<'a>,
        sample: &ControlSample<'_>,
        now_ms: i64,
        billed: bool,
        valid_hash: bool,
    ) -> (Option<Record<'a>>, Option<LeaseRelease<'a>>) {
        let counts = if identity.controller == "closed" {
            &mut self.closed_identities
        } else if let Some(end) = identity.expires_ms {
            if end <= now_ms {
                &mut self.ended_identities
            } else {
                &mut self.active_identities
            }
        } else {
            return (None, None);
        };
        if !valid_hash {
            counts.invalid_call_id += 1;
            return (None, None);
        }
        let Some((created_ms, expires_ms)) = identity
            .created_ms
            .zip(identity.expires_ms)
            .filter(|(start, end)| start < end && *start <= now_ms)
        else {
            counts.invalid_window += 1;
            return (None, None);
        };
        let closed = identity.controller == "closed";
        let (closed_ms, ended_mapping_until_ms, source_mapping_until_ms) = if closed {
            // MarkLiveCallClosed resets the TTL exactly once.
            let time = (1..=RETENTION_MS)
                .contains(&sample.ttl_ms)
                .then(|| now_ms.checked_sub(RETENTION_MS - sample.ttl_ms))
                .flatten()
                .filter(|time| *time >= created_ms);
            let Some(time) = time else {
                counts.invalid_window += 1;
                return (None, None);
            };
            (Some(time), None, None)
        } else {
            let Some(until) = now_ms
                .checked_add(sample.ttl_ms)
                .filter(|_| sample.ttl_ms > 0)
            else {
                counts.invalid_window += 1;
                return (None, None);
            };
            if expires_ms <= now_ms {
                (None, Some(until), None)
            } else {
                (None, None, Some(until))
            }
        };
        let canonical_account = identity.control_account == identity.account_id.to_string();
        let closed_on_cutover = billed && !closed && canonical_account;
        // A source-confirmed close already committed. Releasing that lease
        // does not depend on preserving sideband access in the candidate.
        let source_closed = closed && sample.owner == Some(b"") && canonical_account;
        let release = sample
            .lease
            .filter(|id| !id.is_empty() && (closed_on_cutover || source_closed))
            .map(|id| LeaseRelease {
                account: identity.control_account,
                user: identity.control_user,
                key: identity.control_key,
                lease_hash: Sha256::digest(id).into(),
                source_closed,
            });
        let group_id = identity.entry_group;
        if group_id.is_none() {
            counts.missing_entry_group += 1;
            if !closed_on_cutover {
                return (None, release.filter(|r| r.source_closed));
            }
        }
        let (closed_ms, ended_mapping_until_ms, source_mapping_until_ms) = if closed_on_cutover {
            self.finalized_after_source_billing.staged += 1;
            (Some(now_ms), None, None)
        } else {
            (closed_ms, ended_mapping_until_ms, source_mapping_until_ms)
        };
        let witnessed =
            source_mapping_until_ms
                .zip(sample.slot)
                .and_then(|(mapping, (lease, until))| {
                    let deadline = until.min(expires_ms).min(mapping);
                    (deadline > now_ms).then(|| (Sha256::digest(lease).to_vec(), deadline))
                });
        let (source_lease_hash, source_lease_until_ms) = witnessed.unzip();
        let record = Record {
            hash: identity.hash,
            source_controller: identity.controller,
            user_id: identity.control_user,
            key_id: identity.control_key,
            group_id,
            created_ms,
            expires_ms,
            closed_ms,
            ended_mapping_until_ms,
            source_mapping_until_ms,
            source_account_id: source_mapping_until_ms.map(|_| identity.control_account),
            source_lease_hash,
            source_lease_until_ms,
            closed_on_cutover,
        };
        counts.staged += 1;
        (Some(record), release)
    }
}

impl Stage {
    pub(crate) async fn install_live_identities(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let Some(audit) = self.live_cache_audit.as_ref() else {
            return Ok(());
        };
        let memberships = audit.slot_inventory.staged_memberships;
        let frames = audit.identity_frames;
        let expected_inputs = audit.pending_billing_inputs;
        let source = uuid::Uuid::parse_str(&self.source)?;
        let mut closed = audit.closed_identities;
        let mut ended = audit.ended_identities;
        let mut active = audit.active_identities;
        let mut recovery = audit.finalized_after_source_billing;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        sqlx::query("CREATE TEMP TABLE live_released_memberships(dimension TEXT, principal_id TEXT, lease_hash BLOB, source_closed INTEGER NOT NULL,
            PRIMARY KEY(dimension,principal_id,lease_hash)) WITHOUT ROWID").execute(&mut *tx).await?;
        for index in 0..frames {
            let frame = self.read_frame(&format!("live-identity:{index}"))?;
            let Frame {
                receipt,
                control,
                release,
                pending,
            } = serde_json::from_slice(&frame)?;
            let mut recovered = false;
            if let Some(row) = control {
                let recovered_early = row.closed_on_cutover
                    && row.closed_ms.is_some_and(|closed| closed < row.expires_ms);
                let counts = if recovered_early {
                    &mut active
                } else if row.closed_on_cutover {
                    &mut ended
                } else if row.closed_ms.is_some() {
                    &mut closed
                } else if row.ended_mapping_until_ms.is_some() {
                    &mut ended
                } else {
                    &mut active
                };
                let mapped = row.install_retained(&mut tx, counts).await?;
                if row.closed_on_cutover {
                    let receipt = receipt.context("missing staged Live receipt")?;
                    let actual = receipt.verify(&mut tx, store, &self.source, &row).await?;
                    if !mapped {
                        receipt
                            .close_without_mapping(&mut tx, &self.source, &row)
                            .await?;
                        recovery.installed_without_control_mapping += 1;
                    }
                    recovery.installed_with_zero_actual_cost += u64::from(actual == 0);
                    recovery.installed += 1;
                    recovery.installed_before_media_deadline += u64::from(recovered_early);
                    recovered = true;
                }
            }
            if let Some(release) = release.filter(|r| r.source_closed || recovered) {
                for (dimension, principal) in [
                    ("account", release.account),
                    ("user", release.user),
                    ("api_key", release.key),
                ] {
                    sqlx::query("INSERT OR IGNORE INTO live_released_memberships VALUES(?,?,?,?)")
                        .bind(dimension)
                        .bind(principal)
                        .bind(release.lease_hash.as_slice())
                        .bind(release.source_closed)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            if recovered {
                continue;
            }
            // The financial record survives a missing or expired control mapping.
            if let Some(input) = &pending {
                let bytes = zeroize::Zeroizing::new(serde_json::to_vec(input)?);
                store
                    .archive_live_billing_input(&mut tx, source, &bytes)
                    .await?;
            }
        }
        let totals: (i64, i64, i64) = sqlx::query_as(
            "SELECT count(closed_ms),count(ended_mapping_until_ms),count(source_mapping_until_ms)
             FROM live_call_identities",
        )
        .fetch_one(&mut *tx)
        .await?;
        let (recovered, early): (i64, i64) = sqlx::query_as(
            "SELECT count(*),count(*) FILTER(WHERE closed_ms<expires_ms)
            FROM live_call_identities WHERE closed_ms IS NOT NULL AND source_controller<>'closed'",
        )
        .fetch_one(&mut *tx)
        .await?;
        let detached: i64 =
            sqlx::query_scalar("SELECT count(*) FROM live_unmapped_closures WHERE source_id=?")
                .bind(&self.source)
                .fetch_one(&mut *tx)
                .await?;
        ensure!(
            u64::try_from(detached)? == recovery.installed_without_control_mapping
                && u64::try_from(recovered + detached)? == recovery.installed
                && recovery.installed == recovery.staged,
            "Live terminal closure count differs"
        );
        for (counts, total) in [
            (&closed, totals.0 - recovered),
            (&ended, totals.1 + recovered - early),
            (&active, totals.2 + early),
        ] {
            ensure!(
                counts.installed == u64::try_from(total)?
                    && counts.staged
                        == counts.installed
                            + counts.expired_before_install
                            + counts.unavailable_target_binding,
                "Live projection count differs"
            );
        }
        let controllers: SourceControllers = sqlx::query_as(
            "SELECT count(*) FILTER(WHERE source_controller='pending') AS pending,
                    count(*) FILTER(WHERE source_controller='observer') AS observer,
                    count(*) FILTER(WHERE source_controller='proxy') AS proxy,
                    count(*) FILTER(WHERE source_controller='closed') AS closed
             FROM live_call_identities",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            controllers.closed == totals.0 - recovered
                && controllers.pending + controllers.observer + controllers.proxy
                    == totals.1 + totals.2 + recovered,
            "Live source controller inventory differs"
        );
        let lease_summary = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE source_lease_until_ms IS NULL) AS mappings_without_slot,
                    count(*) FILTER (WHERE source_lease_until_ms <= clock.now_ms) AS mappings_with_expired_slot,
                    count(*) FILTER (WHERE source_lease_until_ms > clock.now_ms) AS mappings_with_current_slot
             FROM live_call_identities CROSS JOIN (SELECT CAST(round(unixepoch('subsec')*1000) AS INTEGER) AS now_ms) clock
             WHERE source_mapping_until_ms IS NOT NULL",
        ).fetch_one(&mut *tx).await?;
        let (installed, expired, missing, released) =
            self.install_slot_inventory(&mut tx, memberships).await?;
        recovery.released_memberships = released.after_billing;
        expected_inputs.verify(&mut tx).await?;
        tx.commit().await?;
        let audit = self
            .live_cache_audit
            .as_mut()
            .context("missing Live audit")?;
        audit.slot_inventory.installed_memberships = installed;
        audit.slot_inventory.expired_before_install = expired;
        audit.slot_inventory.unavailable_target = missing;
        audit.slot_inventory.released_after_source_close = released.after_close;
        audit.installed_source_controllers = controllers;
        audit.installed_lease_evidence = lease_summary;
        audit.finalized_after_source_billing = recovery;
        audit.pending_billing_inputs = expected_inputs;
        audit.closed_identities = closed;
        audit.ended_identities = ended;
        audit.active_identities = active;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_cache::{Audit, Identity};
    use std::io::Seek;
    use uuid::Uuid;

    async fn insert_usage_without_receipt(
        db: &mut sqlx::SqliteConnection,
        owner: &str,
        key: &str,
        request_id: &str,
        live: bool,
    ) -> Result<()> {
        let doc = serde_json::json!({
            "request_id":request_id, "request_type":if live {"live"} else {"sync"}
        });
        sqlx::query("INSERT INTO legacy_usage_history(id,user_id,key_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc)
            VALUES('extra-usage',?,?,1,'fixture',?,0,0,?)")
            .bind(owner).bind(key).bind(if live {5} else {1}).bind(doc.to_string())
            .execute(db).await?;
        Ok(())
    }

    #[tokio::test]
    async fn interleaved_calls_survive_rewind_and_rollback() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("cutover.sqlite");
        let (store, mut db) = crate::archive::empty_copy_with_store(&path).await?;
        let id = Uuid::now_v7();
        let owner = id.to_string();
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'live@example.test','unused','user')")
            .bind(&owner).execute(&mut db).await?;
        sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'live','openai')")
            .bind(&owner)
            .execute(&mut db)
            .await?;
        sqlx::query("INSERT INTO personal_keys(id,user_id,group_id,name,lookup,envelope,policy,created_at,updated_at)
            VALUES(?1,?1,?1,'fixture',zeroblob(32),zeroblob(64),'{}','then','then')")
            .bind(&owner).execute(&mut db).await?;
        let mut stage = Stage::open(&path, Uuid::now_v7(), false, crate::Mode::RehearseKeys)?;
        let mut audit = Audit::default();
        let now: i64 =
            sqlx::query_scalar("SELECT CAST(round(unixepoch('subsec')*1000) AS INTEGER)")
                .fetch_one(&mut db)
                .await?;
        let mut expected = Vec::new();
        let missing_group = Uuid::now_v7().to_string();
        let archived_group = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO groups(id,name,platform,deleted_at) VALUES(?,'former','openai',1)",
        )
        .bind(&archived_group)
        .execute(&mut db)
        .await?;
        let revoked = Uuid::now_v7();
        let revoked_id = revoked.to_string();
        sqlx::query(
            "INSERT INTO personal_keys(id,user_id,name,policy,created_at,updated_at,deleted_at)
            VALUES(?,?,'revoked','{}','then','then','then')",
        )
        .bind(&revoked_id)
        .bind(&owner)
        .execute(&mut db)
        .await?;
        for (index, (state, end)) in [
            ("proxy", now + 600_000),
            ("pending", now - 10_000),
            ("closed", now + 500_000),
            ("observer", now + 800_000),
            ("proxy", now - 20_000),
            ("observer", now + 300_000),
            ("pending", now - 30_000),
            ("pending", now - 40_000),
            ("pending", now - 50_000),
            ("pending", now - 50_000),
            ("observer", now - 10_000),
            ("observer", now - RETENTION_MS - 20_000),
        ]
        .into_iter()
        .enumerate()
        {
            // The oldest verified call lost its 24-hour control retention
            // between the source sample and the candidate installation.
            let sampled = if index == 11 {
                now - RETENTION_MS - 1
            } else {
                now
            };
            let call = format!("fixture-call-{index}");
            let digest = hex::encode(Sha256::digest(call.as_bytes()));
            let identity = Identity {
                hash: &digest,
                route: None,
                legacy_subscription: None,
                tariff: None,
                account_rate_snapshot: None,
                controller: state,
                control_account: &owner,
                control_user: &owner,
                control_key: if index == 5 { &revoked_id } else { &owner },
                entry_group: match index {
                    4 => Some(&archived_group),
                    7 => Some(&missing_group),
                    10 => None,
                    _ => Some(&owner),
                }
                .map(String::as_str),
                entry_group_known: index != 10,
                user_id: id,
                api_key_id: if index == 5 { revoked } else { id },
                account_id: id,
                created_ms: Some(sampled - 100_000),
                window_ms: Some(end - (sampled - 100_000)),
                expires_ms: Some(end),
            };
            let ttl = if state == "closed" {
                RETENTION_MS - 500
            } else {
                600_000
            };
            let usage_id = format!("fixture-usage-{index}");
            let expected_paid = if index == 4 {
                "0.0000000000"
            } else {
                "0.1400000000"
            };
            let receipt = matches!(index, 4 | 5 | 7 | 9 | 10 | 11).then_some(Receipt {
                usage_id: &usage_id,
                account: &owner,
                billing_group: &owner,
                subscription: None,
                billing_type: 0,
                model: "fixture",
                inbound: Some("/v1/live"),
                fingerprint: "source-fingerprint",
                duration_ms: 10_000,
                usage_us: (sampled - 30_000) * 1000 + 739,
                requested_model: Some("fixture"),
                upstream_model: None,
                pricing: UsagePricing {
                    user_rate: "1.0000",
                    account_rate: Some("0.8000"),
                    account_stats_cost: None,
                    account_points: "0.20000000000000",
                },
                base_cost: "0.2500000000",
                paid_cost: expected_paid,
            });
            if matches!(index, 4 | 5 | 7 | 10 | 11) {
                let log = serde_json::json!({"account_id":owner,"request_id":digest,"session_id":digest,"request_type":"live","billing_type":0,"inbound_endpoint":"/v1/live",
                    "input_cost":0,"output_cost":0,"cache_creation_cost":0,"cache_read_cost":0,"image_input_cost":0,"image_output_cost":0,
                    "rate_multiplier":1,"account_billed_points":0.2,"duration_ms":10_000,"total_cost":0.25,"actual_cost":if index==4 {0.0} else {0.14},
                    "input_tokens":0,"output_tokens":0,"cache_creation_tokens":0,"cache_read_tokens":0,
                    "cache_creation_5m_tokens":0,"cache_creation_1h_tokens":0,"cache_creation_30m_tokens":0,"cache_creation_12h_tokens":0,
                    "image_count":0,"image_input_tokens":0,"image_output_tokens":0});
                sqlx::query("INSERT INTO legacy_usage_history(id,user_id,key_id,group_id,measured_us,raw_model,original_requested_model,raw_kind,raw_stream,hide_old_test,doc,admin_doc)
                    VALUES(?,?,?,?,?,'fixture','fixture',5,0,0,?,?)")
                    .bind(&usage_id).bind(&owner).bind(identity.control_key).bind(&owner)
                     .bind((sampled-30_000)*1000+739).bind(log.to_string()).bind(serde_json::json!({"account_rate_multiplier":0.8,"upstream_endpoint":"/backend-api/codex/realtime/calls"}).to_string()).execute(&mut db).await?;
                sqlx::query("INSERT INTO usage_billing_keys(key_id,request_tag,fingerprint,source,archived_us,archive_created_us)
                    VALUES(?,?,?,?,1,1)")
                    .bind(identity.control_key).bind(store.billing_request_tag(&digest))
                    .bind(store.legacy_billing_fingerprint("source-fingerprint")).bind(&stage.source).execute(&mut db).await?;
            }
            audit.collect_identity(
                &mut stage,
                &identity,
                ControlSample {
                    call_id: match index {
                        8 => None,
                        9 => Some(b"fixture-other-call"),
                        _ => Some(call.as_bytes()),
                    },
                    owner: Some(b""),
                    ttl_ms: if index == 6 { 1 } else { ttl },
                    pending: (index >= 4).then(|| {
                        serde_json::json!({
                            "call_hash":digest,"key_id":identity.control_key,"source_account_id":owner,
                            "receipt_state":if matches!(index, 6 | 8) { "none_observed" } else { "observed" },
                            "model":"fixture-archived-model",
                            "user_id":owner,"plain_openai_account":true,"sampled_ms":if index==6 {now-10_000} else {sampled},
                            "created_ms":identity.created_ms,"expires_ms":end,
                            "billing_snapshot":serde_json::json!({"GroupID":owner,"Platform":"openai",
                                "RateMultiplier":1.5,"RealtimePricePerMin":null}).to_string()
                        })
                    }),
                    slot: Some((b"fixture-slot", now + 50_000)),
                    lease: Some(match index {
                        2 => b"closed-slot",
                        4 => b"billed-slot",
                        5 => b"early-slot",
                        7 => b"unmapped-slot",
                        _ => b"fixture-slot",
                    }),
                },
                if index == 6 { now - 10_000 } else { sampled },
                receipt,
            )?;
            if index < 6 {
                expected.push((digest, state, end));
            }
        }
        let hash = Sha256::digest(b"fixture-slot").to_vec();
        for (index, (dimension, principal, until)) in [
            ("account", owner.as_str(), now + 50_000),
            ("api_key", owner.as_str(), now + 45_000),
            ("user", owner.as_str(), now - 1),
            ("user", "missing", now + 50_000),
        ]
        .into_iter()
        .enumerate()
        {
            let row = serde_json::json!({"dimension":dimension,"principal":principal,"lease_hash":hash,"until_ms":until});
            stage.write_frame(&format!("live-slot:{index}"), &serde_json::to_vec(&row)?)?;
            audit.slot_inventory.staged_memberships += 1;
        }
        // Only the settled call's exact memberships can be released. Another
        // principal with the same lease digest keeps its independent slot.
        for (dimension, principal) in [
            ("user", owner.as_str()),
            ("api_key", &owner),
            ("account", &owner),
            ("account", "other-account"),
        ] {
            let index = audit.slot_inventory.staged_memberships;
            let frame = serde_json::json!({"dimension":dimension,"principal":principal,
                "lease_hash":Sha256::digest(b"billed-slot").to_vec(),"until_ms":now+50_000,"unique_call":true});
            stage.write_frame(&format!("live-slot:{index}"), &serde_json::to_vec(&frame)?)?;
            audit.slot_inventory.staged_memberships += 1;
        }
        for dimension in ["account", "user", "api_key"] {
            let index = audit.slot_inventory.staged_memberships;
            let frame = serde_json::json!({"dimension":dimension,"principal":owner,"lease_hash":Sha256::digest(b"unmapped-slot").to_vec(),
                "until_ms":now+50_000,"unique_call":dimension!="api_key"});
            stage.write_frame(&format!("live-slot:{index}"), &serde_json::to_vec(&frame)?)?;
            audit.slot_inventory.staged_memberships += 1;
        }
        // The source already removed the key slot before cutover.
        for dimension in ["account", "user"] {
            let index = audit.slot_inventory.staged_memberships;
            let frame = serde_json::json!({"dimension":dimension,"principal":owner,
                "lease_hash":Sha256::digest(b"closed-slot").to_vec(),"until_ms":now+50_000,"unique_call":true});
            stage.write_frame(&format!("live-slot:{index}"), &serde_json::to_vec(&frame)?)?;
            audit.slot_inventory.staged_memberships += 1;
        }
        stage.write_frame("next-module", b"fixture")?;
        stage.live_cache_audit = Some(audit);
        // A storage fault after two good writes must not publish a partial batch.
        sqlx::raw_sql("CREATE TRIGGER discard_closed AFTER INSERT ON live_call_identities
            WHEN NEW.closed_ms IS NOT NULL BEGIN DELETE FROM live_call_identities WHERE call_hash=NEW.call_hash; END;")
            .execute(&mut db).await?;
        stage.spool.rewind()?;
        assert!(stage.install_live_identities(&path, &store).await.is_err());
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM live_call_identities")
                .fetch_one(&mut db)
                .await?,
            0
        );
        sqlx::query("DROP TRIGGER discard_closed")
            .execute(&mut db)
            .await?;
        sqlx::raw_sql("CREATE TRIGGER change_slot AFTER INSERT ON live_imported_slots WHEN NEW.dimension='api_key'
            BEGIN UPDATE live_imported_slots SET until_ms=until_ms+1 WHERE dimension=NEW.dimension
                AND principal_id=NEW.principal_id AND lease_hash=NEW.lease_hash; END;").execute(&mut db).await?;
        stage.spool.rewind()?;
        assert!(stage.install_live_identities(&path, &store).await.is_err());
        let remaining: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM live_call_identities),
            (SELECT count(*) FROM live_slot_inventory_source),(SELECT count(*) FROM live_imported_slots)")
            .fetch_one(&mut db).await?;
        assert_eq!(remaining, (0, 0, 0));
        let inputs: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_live_billing_inputs")
            .fetch_one(&mut db)
            .await?;
        assert_eq!(inputs, 0);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM live_unmapped_closures")
                .fetch_one(&mut db)
                .await?,
            0
        );
        sqlx::query("DROP TRIGGER change_slot")
            .execute(&mut db)
            .await?;
        // The same row counts and call IDs cannot compensate for another payment
        // amount or another request fingerprint. Both faults roll back all closes.
        sqlx::raw_sql("CREATE TRIGGER change_closure AFTER INSERT ON live_unmapped_closures
            BEGIN UPDATE live_unmapped_closures SET closed_ms=closed_ms+1 WHERE source_id=NEW.source_id AND call_hash=NEW.call_hash; END;").execute(&mut db).await?;
        stage.spool.rewind()?;
        let error = stage
            .install_live_identities(&path, &store)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("closure readback differs"));
        let partial:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM live_unmapped_closures),(SELECT count(*) FROM live_call_identities)").fetch_one(&mut db).await?;
        assert_eq!(partial, (0, 0));
        sqlx::query("DROP TRIGGER change_closure")
            .execute(&mut db)
            .await?;
        sqlx::query("UPDATE legacy_usage_history SET group_id=? WHERE id='fixture-usage-7'")
            .bind(&missing_group)
            .execute(&mut db)
            .await?;
        stage.spool.rewind()?;
        let error = stage
            .install_live_identities(&path, &store)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("lacks matching Live usage"));
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM live_call_identities")
                .fetch_one(&mut db)
                .await?,
            0
        );
        sqlx::query("UPDATE legacy_usage_history SET group_id=? WHERE id='fixture-usage-7'")
            .bind(&owner)
            .execute(&mut db)
            .await?;
        // Change one historical field without touching the call ID, duration or customer charge.
        // After fixing it, the same staged snapshot can be replayed.
        for (change, restore, expected) in [
            (
                "doc=json_set(doc,'$.image_output_cost',0.0000000001)",
                "doc=json_set(doc,'$.image_output_cost',0)",
                "unexpected Live token or image cost",
            ),
            (
                "doc=json_remove(doc,'$.cache_read_cost')",
                "doc=json_set(doc,'$.cache_read_cost',0)",
                "invalid Live token or image cost",
            ),
            (
                "measured_us=measured_us+1",
                "measured_us=measured_us-1",
                "lacks matching Live usage",
            ),
            (
                "original_requested_model=NULL",
                "original_requested_model='fixture'",
                "lacks matching Live usage",
            ),
            (
                "upstream_model='another'",
                "upstream_model=NULL",
                "lacks matching Live usage",
            ),
            (
                "admin_doc=json_set(admin_doc,'$.account_stats_cost',0)",
                "admin_doc=json_remove(admin_doc,'$.account_stats_cost')",
                "Live pricing differs",
            ),
            (
                "admin_doc=json_set(admin_doc,'$.account_rate_multiplier',null)",
                "admin_doc=json_set(admin_doc,'$.account_rate_multiplier',0.8)",
                "Live pricing differs",
            ),
            (
                "doc=json_set(doc,'$.account_billed_points',0.201)",
                "doc=json_set(doc,'$.account_billed_points',0.2)",
                "Live pricing differs",
            ),
            (
                "doc=json_set(doc,'$.rate_multiplier',0)",
                "doc=json_set(doc,'$.rate_multiplier',1)",
                "Live pricing differs",
            ),
        ] {
            let update = |set: &str| {
                format!("UPDATE legacy_usage_history SET {set} WHERE id='fixture-usage-7'")
            };
            sqlx::query(&update(change)).execute(&mut db).await?;
            stage.spool.rewind()?;
            let error = stage
                .install_live_identities(&path, &store)
                .await
                .unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
            let partial: (i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*) FROM live_call_identities),(SELECT count(*) FROM live_unmapped_closures)"
            ).fetch_one(&mut db).await?;
            assert_eq!(partial, (0, 0));
            sqlx::query(&update(restore)).execute(&mut db).await?;
        }
        sqlx::query("UPDATE legacy_usage_history SET doc=json_set(doc,'$.actual_cost',1) WHERE id='fixture-usage-4'")
            .execute(&mut db).await?;
        stage.spool.rewind()?;
        let error = stage
            .install_live_identities(&path, &store)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("Live usage amount differs"));
        sqlx::query("UPDATE legacy_usage_history SET doc=json_set(doc,'$.actual_cost',0) WHERE id='fixture-usage-4'")
            .execute(&mut db).await?;
        sqlx::query("UPDATE legacy_usage_history SET video_meter=json_object('seconds',5) WHERE id='fixture-usage-4'")
            .execute(&mut db).await?;
        stage.spool.rewind()?;
        let error = stage
            .install_live_identities(&path, &store)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("lacks matching Live usage"));
        sqlx::query("UPDATE legacy_usage_history SET video_meter=NULL WHERE id='fixture-usage-4'")
            .execute(&mut db)
            .await?;
        let tag = store.billing_request_tag(&hex::encode(Sha256::digest(b"fixture-call-5")));
        sqlx::query("UPDATE usage_billing_keys SET fingerprint=zeroblob(32) WHERE request_tag=?")
            .bind(&tag)
            .execute(&mut db)
            .await?;
        stage.spool.rewind()?;
        let error = stage
            .install_live_identities(&path, &store)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("lacks matching Live usage"));
        let partial: (i64,i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM live_call_identities),
            (SELECT count(*) FROM live_imported_slots),(SELECT count(*) FROM legacy_live_billing_inputs)")
            .fetch_one(&mut db).await?;
        assert_eq!(partial, (0, 0, 0));
        sqlx::query("UPDATE usage_billing_keys SET fingerprint=? WHERE request_tag=?")
            .bind(store.legacy_billing_fingerprint("source-fingerprint"))
            .bind(tag)
            .execute(&mut db)
            .await?;
        // A second key may have a durable billing receipt even without a usage row.
        let foreign_tag =
            store.billing_request_tag(&hex::encode(Sha256::digest(b"fixture-call-7")));
        sqlx::query("INSERT INTO usage_billing_keys(key_id,request_tag,fingerprint,source,archived_us,archive_created_us)
            VALUES(?,?,zeroblob(32),?,1,1)").bind(&revoked_id).bind(&foreign_tag).bind(&stage.source)
            .execute(&mut db).await?;
        stage.spool.rewind()?;
        let error = stage
            .install_live_identities(&path, &store)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("lacks matching Live usage"));
        let partial: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM live_call_identities),
            (SELECT count(*) FROM live_unmapped_closures)",
        )
        .fetch_one(&mut db)
        .await?;
        assert_eq!(partial, (0, 0));
        sqlx::query("DELETE FROM usage_billing_keys WHERE key_id=? AND request_tag=?")
            .bind(&revoked_id)
            .bind(foreign_tag)
            .execute(&mut db)
            .await?;
        let closed_hash = hex::encode(Sha256::digest(b"fixture-call-7"));
        for (key, live) in [(&owner, true), (&revoked_id, true), (&owner, false)] {
            insert_usage_without_receipt(&mut db, &owner, key, &closed_hash, live).await?;
            stage.spool.rewind()?;
            let error = stage
                .install_live_identities(&path, &store)
                .await
                .unwrap_err();
            assert!(error.to_string().contains("lacks matching Live usage"));
            let partial: (i64,i64) = sqlx::query_as("SELECT
                (SELECT count(*) FROM live_call_identities), (SELECT count(*) FROM live_unmapped_closures)")
                .fetch_one(&mut db).await?;
            assert_eq!(partial, (0, 0));
            sqlx::query("DELETE FROM legacy_usage_history WHERE id='extra-usage'")
                .execute(&mut db)
                .await?;
        }
        // An unrelated non-Live request on a different key can share the digest.
        insert_usage_without_receipt(&mut db, &owner, &revoked_id, &closed_hash, false).await?;
        stage.spool.rewind()?;
        stage.install_live_identities(&path, &store).await?;
        let digest = hex::encode(Sha256::digest(b"fixture-call-6"));
        let stored: (bool, bool) = sqlx::query_as("SELECT
            NOT EXISTS(SELECT 1 FROM live_call_identities WHERE call_hash=i.call_hash),
            instr(i.envelope,CAST('fixture-archived-model' AS BLOB))=0
            FROM legacy_live_billing_inputs i WHERE key_id=? AND request_tag=? AND receipt_state='none_observed'")
            .bind(&owner).bind(store.billing_request_tag(&digest)).fetch_one(&mut db).await?;
        assert_eq!(stored, (true, true));
        let unknown_group: Option<String> = sqlx::query_scalar(
            "SELECT entry_group_id FROM live_unmapped_closures WHERE call_hash=?",
        )
        .bind(Sha256::digest(b"fixture-call-10").as_slice())
        .fetch_one(&mut db)
        .await?;
        assert_eq!(unknown_group, None);
        let preserved: Vec<String> =
            sqlx::query_scalar("SELECT dimension FROM live_imported_slots WHERE lease_hash=?")
                .bind(Sha256::digest(b"unmapped-slot").as_slice())
                .fetch_all(&mut db)
                .await?;
        assert_eq!(preserved, ["api_key"]);
        let expired: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM live_call_identities WHERE call_hash=?1),
            (SELECT closed_ms FROM live_unmapped_closures WHERE call_hash=?1)",
        )
        .bind(Sha256::digest(b"fixture-call-11").as_slice())
        .fetch_one(&mut db)
        .await?;
        assert_eq!(expired, (0, now - RETENTION_MS - 1));
        let missing_hash = Sha256::digest(b"fixture-call-7");
        let retained: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM live_call_identities WHERE call_hash=?1),
                    (SELECT count(*) FROM legacy_live_billing_inputs WHERE call_hash=?1 AND receipt_state='observed')"
        ).bind(missing_hash.as_slice()).fetch_one(&mut db).await?;
        assert_eq!(retained, (0, 0));
        let closure: (String, String, i64) = sqlx::query_as(
            "SELECT usage_id,entry_group_id,closed_ms FROM live_unmapped_closures
            WHERE source_id=? AND call_hash=? AND user_id=? AND key_id=? AND source_account_id=?",
        )
        .bind(&stage.source)
        .bind(missing_hash.as_slice())
        .bind(&owner)
        .bind(&owner)
        .bind(&owner)
        .fetch_one(&mut db)
        .await?;
        assert_eq!(closure, ("fixture-usage-7".into(), missing_group, now));
        let audit = stage.live_cache_audit.as_ref().unwrap();
        let states = &audit.installed_source_controllers;
        assert_eq!(
            (states.proxy, states.pending, states.closed, states.observer),
            (2, 1, 1, 2)
        );
        assert_eq!(audit.pending_with_unverified_call_id, 2);
        for index in [8, 9] {
            let hash = Sha256::digest(format!("fixture-call-{index}").as_bytes());
            let quarantined: (bool, bool) = sqlx::query_as(
                "SELECT NOT EXISTS(SELECT 1 FROM live_call_identities WHERE call_hash=?1),
                    EXISTS(SELECT 1 FROM legacy_live_billing_inputs WHERE call_hash=?1 AND receipt_state='unknown')",
            )
            .bind(hash.as_slice())
            .fetch_one(&mut db)
            .await?;
            assert_eq!(quarantined, (true, true));
        }
        assert_eq!(
            stage
                .live_cache_audit
                .as_ref()
                .unwrap()
                .source_billed_awaiting_close,
            0
        );
        let source = stage.source.parse()?;
        let preview = serde_json::to_value(store.preview_live_prices(&mut db, source).await?)?;
        assert_eq!(preview["group_quotes"], 1);
        assert_eq!(preview["before_dynamic_discounts"], "0.08750000");
        sqlx::query("DELETE FROM legacy_usage_history WHERE id='extra-usage'")
            .execute(&mut db)
            .await?;
        for (key, live, quotes) in [
            (&owner, true, 0),
            (&revoked_id, true, 0),
            (&owner, false, 0),
            (&revoked_id, false, 1),
        ] {
            insert_usage_without_receipt(&mut db, &owner, key, &digest, live).await?;
            let preview = serde_json::to_value(store.preview_live_prices(&mut db, source).await?)?;
            assert_eq!(preview["group_quotes"], quotes);
            assert_eq!(preview["receipt_or_uncertain"], 3 - quotes);
            assert_eq!(preview["candidate_usage_without_receipt"], 1 - quotes);
            sqlx::query("DELETE FROM legacy_usage_history WHERE id='extra-usage'")
                .execute(&mut db)
                .await?;
        }
        let pending_tag = store.billing_request_tag(&digest);
        for receipt_key in [&revoked_id, &owner] {
            sqlx::query("INSERT INTO usage_billing_keys(key_id,request_tag,fingerprint,source,archived_us,archive_created_us)
                VALUES(?,?,zeroblob(32),?,1,1)").bind(receipt_key).bind(&pending_tag)
                .bind(&stage.source).execute(&mut db).await?;
            let preview = serde_json::to_value(store.preview_live_prices(&mut db, source).await?)?;
            assert_eq!(preview["receipt_or_uncertain"], 3);
            assert_eq!(preview["before_dynamic_discounts"], "0.00000000");
            if receipt_key == &revoked_id {
                sqlx::query("DELETE FROM usage_billing_keys WHERE key_id=? AND request_tag=?")
                    .bind(receipt_key)
                    .bind(&pending_tag)
                    .execute(&mut db)
                    .await?;
            }
        }
        let forwarded_hash = hex::encode(Sha256::digest(b"fixture-forwarded-call"));
        let identity = Identity {
            hash: &forwarded_hash,
            route: None,
            legacy_subscription: None,
            tariff: None,
            account_rate_snapshot: None,
            controller: "pending",
            control_account: &owner,
            control_user: &owner,
            control_key: &owner,
            entry_group: Some(&owner),
            entry_group_known: true,
            user_id: id,
            api_key_id: id,
            account_id: id,
            created_ms: Some(now - 121_000),
            window_ms: Some(120_000),
            expires_ms: Some(now - 1000),
        };
        let subscription = Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO user_subscriptions(id,user_id,group_id,status,starts_at_us,expires_at_us)
            VALUES(?1,?2,?2,'active',1,?3)",
        )
        .bind(&subscription)
        .bind(&owner)
        .bind(now * 1000 + 1)
        .execute(&mut db)
        .await?;
        let snapshot = serde_json::json!({"GroupID":owner,"Platform":"openai","RateMultiplier":1.5,
            "SubscriptionType":"subscription","SubscriptionID":subscription,"BillingType":0,
            "RealtimePricePerMin":null,"AccountRateMultiplier":0.5,"AccountType":"apikey",
            "APIKeyQuota":2,"APIKeyRateLimit1d":1,"AccountQuotaWeeklyLimit":3})
        .to_string();
        let fields = crate::live_cache::pending::Fields {
            model: Some(b"fixture-live-one"),
            snapshot: Some(snapshot.as_bytes()),
            subscription: None,
            endpoint: None,
            agent: None,
            ip: None,
            lease: None,
        };
        let account = crate::live_cache::UsageMatch {
            openai_forwarding: Some(
                r#"{"fixture-*":"fallback","fixture-live-*":"priced-live","obsolete":5}"#.into(),
            ),
            key_owner_matches: Some(true),
            ..Default::default()
        };
        let evidence = crate::live_cache::BillingEvidence {
            current_table_present: true,
            archive_table_present: true,
            ..Default::default()
        };
        let body = fields.capture(&identity, &account, &evidence, now);
        assert_eq!(body["billing_model"], "priced-live");
        let frozen = serde_json::to_vec(&body)?;
        for _ in 0..2 {
            store
                .archive_live_billing_input(&mut db, source, &frozen)
                .await?;
        }
        let mut changed = body.clone();
        changed["billing_model"] = "other-price".into();
        assert!(
            store
                .archive_live_billing_input(&mut db, source, &serde_json::to_vec(&changed)?)
                .await
                .is_err()
        );
        store
            .archive_live_billing_input(&mut db, source, &frozen)
            .await?;
        let config = serde_json::json!({"apply_pricing_to_account_stats":false,"account_stats_pricing_rules":[
            {"id":"fixture-stats","name":"Live","account_ids":[owner],"group_ids":[],
            "pricing":[{"platform":"openai","models":["fixture-live-one"],"billing_mode":"per_request","per_request_price":0.4}]}],
            "model_pricing":[{"platform":"openai","models":["priced-live"],"billing_mode":"per_request","per_request_price":0.125}]});
        sqlx::query(
            "INSERT INTO model_channels(id,name,description,status,config,created_us,updated_us)
            VALUES('live','live','','active',?,1,1)",
        )
        .bind(config.to_string())
        .execute(&mut db)
        .await?;
        sqlx::query("INSERT INTO model_channel_groups(group_id,channel_id) VALUES(?,'live')")
            .bind(&owner)
            .execute(&mut db)
            .await?;
        // A frozen dynamic winner consumes the imported owner's allowance at the
        // account price. Each projection observes the same funds without spending.
        let dynamic_source = Uuid::now_v7();
        let sale = Uuid::now_v7().to_string();
        let mut dynamic = body.clone();
        let mut frozen: serde_json::Value = serde_json::from_str(&snapshot)?;
        frozen["SubscriptionID"] = "".into();
        frozen["RatePlan"] = serde_json::json!({"group_id":owner,"non_dynamic_multiplier":2,
            "peak_multiplier":1,"selected_dynamic_rule_id":sale,"dynamic_candidates":[
            {"rule_id":"other","discount_coefficient":0.1},{"rule_id":sale,"quota_key":"period",
            "discount_coefficient":0.5,"personal_quota_amount":0.10,"shared_quota_amount":5}]});
        dynamic["billing_snapshot"] = frozen.to_string().into();
        store
            .archive_live_billing_input(&mut db, dynamic_source, &serde_json::to_vec(&dynamic)?)
            .await?;
        sqlx::query("INSERT INTO wallet_balances(user_id,recharge_balance) VALUES(?,'0.10000000')
            ON CONFLICT(user_id) DO UPDATE SET recharge_balance=excluded.recharge_balance,bonus_balance='0.00000000'")
            .bind(&owner).execute(&mut db).await?;
        sqlx::query("INSERT INTO user_dynamic_rate_usage VALUES(?1,?1,?2,'period','0.05000000')")
            .bind(&owner)
            .bind(&sale)
            .execute(&mut db)
            .await?;
        for (funds, cost, quota) in [
            ("0.10000000", "0.43750000", "0.05000000"),
            ("0.01000000", "0.49000000", "0.00800000"),
        ] {
            sqlx::query("UPDATE wallet_balances SET recharge_balance=? WHERE user_id=?")
                .bind(funds)
                .bind(&owner)
                .execute(&mut db)
                .await?;
            for _ in 0..2 {
                let price = serde_json::to_value(
                    store.preview_live_prices(&mut db, dynamic_source).await?,
                )?;
                assert_eq!(
                    price["normal_mode_postings"],
                    serde_json::json!({
                        "projected_quotes":1,"unavailable_quotes":0,"totals":{
                            "wallet":cost,"subscription":"0.00000000","key_quota":cost,"key_rate_windows":cost,
                            "account_quota":"0.12500000"
                        }
                    })
                );
                assert_eq!(
                    price["simple_mode_postings"]["key_rate_windows_if_enabled"],
                    "0.37500000"
                );
                assert_eq!(price["before_dynamic_discounts"], "0.37500000");
                assert_eq!(
                    price["candidate_customer_price"],
                    serde_json::json!({
                    "fixed_quotes":0,"dynamic_quotes":1,"missing_inputs":0,"amount":cost,"personal_quota_usage":quota})
                );
            }
            let saved:(String,String)=sqlx::query_as("SELECT w.recharge_balance,r.used_amount FROM wallet_balances w
                JOIN user_dynamic_rate_usage r ON r.user_id=w.user_id WHERE w.user_id=? AND r.rule_id=?")
                .bind(&owner).bind(&sale).fetch_one(&mut db).await?;
            assert_eq!(saved, (funds.to_owned(), "0.05000000".to_owned()));
        }
        // A standard group can retain a linked subscription. Only a selected
        // dynamic rule also assigns the wallet's final cost to that subscription.
        for (kind, linked, selected, amount, quota, wallet, subscription_cost) in [
            (
                "subscription",
                true,
                sale.as_str(),
                "0.50000000",
                "0.00000000",
                "0.00000000",
                "0.50000000",
            ),
            (
                "standard",
                true,
                sale.as_str(),
                "0.49000000",
                "0.00800000",
                "0.49000000",
                "0.49000000",
            ),
            (
                "standard",
                true,
                "",
                "0.37500000",
                "0.00000000",
                "0.37500000",
                "0.00000000",
            ),
            (
                "subscription",
                false,
                "",
                "0.37500000",
                "0.00000000",
                "0.37500000",
                "0.00000000",
            ),
        ] {
            let scenario = Uuid::now_v7();
            frozen["SubscriptionType"] = kind.into();
            frozen["SubscriptionID"] = if linked { &subscription } else { "" }.into();
            frozen["RatePlan"]["selected_dynamic_rule_id"] = selected.into();
            dynamic["billing_snapshot"] = frozen.to_string().into();
            store
                .archive_live_billing_input(&mut db, scenario, &serde_json::to_vec(&dynamic)?)
                .await?;
            let projected =
                serde_json::to_value(store.preview_live_prices(&mut db, scenario).await?)?;
            let count = u64::from(!selected.is_empty());
            let totals = &projected["normal_mode_postings"]["totals"];
            assert_eq!(totals["wallet"], wallet);
            assert_eq!(totals["subscription"], subscription_cost);
            assert_eq!(
                projected["candidate_customer_price"],
                serde_json::json!({
                "fixed_quotes":1-count,"dynamic_quotes":count,"missing_inputs":0,"amount":amount,
                "personal_quota_usage":quota})
            );
        }
        let preview = serde_json::to_value(store.preview_live_prices(&mut db, source).await?)?;
        assert_eq!(preview["channel_quotes"], 1);
        assert_eq!(preview["group_quotes"], 0);
        assert_eq!(preview["receipt_or_uncertain"], 3);
        assert_eq!(preview["before_dynamic_discounts"], "0.37500000");
        assert_eq!(preview["hydrated_quotes"], 0);
        assert_eq!(
            preview["account_usage"],
            serde_json::json!({
                "custom_price_quotes":1,"total_cost_quotes":0,"missing_inputs":0,"amount":"0.20000000"
            })
        );
        // An older call has only Redis identity and the group tariff recovered
        // from the paired database. The raw Redis field stays distinguishable.
        let legacy_hash = hex::encode(Sha256::digest(b"fixture-legacy-price"));
        let identity = Identity {
            hash: &legacy_hash,
            created_ms: Some(now - 61_000),
            window_ms: Some(60_000),
            ..identity
        };
        let fields = crate::live_cache::pending::Fields {
            snapshot: None,
            model: Some(b"old-audio"),
            subscription: None,
            endpoint: None,
            agent: None,
            ip: None,
            lease: None,
        };
        let recovered = serde_json::json!({
            "GroupID":owner,"Platform":"openai","RateMultiplier":1,"RealtimePricePerMin":0.125,
            "AccountRateMultiplier":-1,
            "SubscriptionType":"standard","SubscriptionID":subscription,"BillingType":1,
            "AccountQuotaLimit":" +2.50 ","AccountQuotaDailyLimit":null,"AccountQuotaWeeklyLimit":7
        });
        let account = crate::live_cache::UsageMatch {
            shadow_account: true,
            openai_forwarding: Some("{}".into()),
            hydrated_snapshot: Some(recovered.to_string()),
            key_owner_matches: Some(true),
            ..Default::default()
        };
        let body = fields.capture(&identity, &account, &evidence, now);
        assert!(body["billing_snapshot"].is_null());
        assert_eq!(body["plain_openai_account"], false);
        assert_eq!(body["billing_model"], "old-audio");
        assert_eq!(
            body["hydrated_billing_snapshot"]["AccountQuotaLimit"].to_string(),
            "2.5"
        );
        assert_eq!(
            body["hydrated_billing_snapshot"]["AccountQuotaDailyLimit"],
            0
        );
        store
            .archive_live_billing_input(&mut db, source, &serde_json::to_vec(&body)?)
            .await?;
        let preview = serde_json::to_value(store.preview_live_prices(&mut db, source).await?)?;
        assert_eq!(preview["group_quotes"], 1);
        assert_eq!(preview["hydrated_quotes"], 1);
        assert_eq!(preview["before_dynamic_discounts"], "0.50000000");
        assert_eq!(
            preview["account_usage"],
            serde_json::json!({
                "custom_price_quotes":1,"total_cost_quotes":1,"missing_inputs":0,"amount":"0.32500000"
            })
        );
        let wallet = serde_json::json!({"quotes":1,"before_dynamic_discounts":"0.12500000"});
        let subscribed = serde_json::json!({"quotes":1,"before_dynamic_discounts":"0.37500000"});
        assert_eq!(
            preview["billing_routes"],
            serde_json::json!({"wallet":wallet,"subscription":subscribed})
        );
        sqlx::query("UPDATE user_subscriptions SET expires_at_us=? WHERE id=?")
            .bind(now * 1000)
            .bind(&subscription)
            .execute(&mut db)
            .await?;
        let expired = serde_json::to_value(store.preview_live_prices(&mut db, source).await?)?;
        assert_eq!(
            expired["billing_routes"],
            serde_json::json!({"wallet":wallet,"subscription_inactive":subscribed})
        );
        assert_eq!(
            expired["before_dynamic_discounts"],
            preview["before_dynamic_discounts"]
        );
        // Fixed Go snapshots decode a missing audio-price pointer as nil and
        // a missing or null numeric multiplier as zero. Only positive quotes
        // would increment an expired subscription's counters.
        let partial_source = Uuid::now_v7();
        for (index, rate) in [
            None,
            Some(serde_json::Value::Null),
            Some(serde_json::json!(2)),
            Some(serde_json::json!("invalid")),
        ]
        .into_iter()
        .enumerate()
        {
            let mut snapshot = serde_json::json!({"GroupID":owner,"Platform":"openai",
                "SubscriptionType":"subscription","SubscriptionID":subscription});
            if let Some(rate) = rate {
                snapshot["RateMultiplier"] = rate;
            }
            let mut partial = body.clone();
            partial["call_hash"] = hex::encode(Sha256::digest(format!("partial-{index}"))).into();
            partial["billing_snapshot"] = snapshot.to_string().into();
            store
                .archive_live_billing_input(&mut db, partial_source, &serde_json::to_vec(&partial)?)
                .await?;
        }
        let partial =
            serde_json::to_value(store.preview_live_prices(&mut db, partial_source).await?)?;
        assert_eq!(partial["group_quotes"], 3);
        assert_eq!(partial["missing_inputs"], 1);
        assert_eq!(partial["hydrated_quotes"], 0);
        assert_eq!(
            partial["billing_routes"],
            serde_json::json!({
                "subscription":{"quotes":2,"before_dynamic_discounts":"0.00000000"},
                "subscription_inactive":{"quotes":1,"before_dynamic_discounts":"0.10000000"}
            })
        );
        // The fee projected before applying the selected rule is only an input.
        // A positive fallback can require an active subscription even at zero
        // initial price; a fallback that rounds to zero needs no subscription write.
        frozen["SubscriptionType"] = "subscription".into();
        frozen["SubscriptionID"] = subscription.clone().into();
        frozen["RatePlan"]["selected_dynamic_rule_id"] = sale.clone().into();
        for (initial, base, peak, route, posted) in [
            (
                0,
                serde_json::json!(2),
                serde_json::json!(1),
                "subscription_inactive",
                false,
            ),
            (
                1,
                serde_json::json!(0.0001),
                serde_json::json!(0.0001),
                "subscription",
                true,
            ),
        ] {
            let scenario = Uuid::now_v7();
            frozen["RateMultiplier"] = initial.into();
            frozen["RatePlan"]["non_dynamic_multiplier"] = base;
            frozen["RatePlan"]["peak_multiplier"] = peak;
            dynamic["billing_snapshot"] = frozen.to_string().into();
            store
                .archive_live_billing_input(&mut db, scenario, &serde_json::to_vec(&dynamic)?)
                .await?;
            let result = serde_json::to_value(store.preview_live_prices(&mut db, scenario).await?)?;
            assert_eq!(result["billing_routes"][route]["quotes"], 1);
            let postings = &result["normal_mode_postings"];
            assert_eq!(postings["projected_quotes"], u64::from(posted));
            assert_eq!(postings["unavailable_quotes"], u64::from(!posted));
            assert_eq!(postings["totals"]["subscription"], "0.00000000");
            assert_eq!(
                postings["totals"]["account_quota"],
                if posted { "0.12500000" } else { "0.00000000" }
            );
            assert_eq!(
                result["simple_mode_postings"]["key_rate_windows_if_enabled"],
                if initial == 0 {
                    "0.00000000"
                } else {
                    "0.25000000"
                }
            );
        }
        let other = Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,'other@example.test','unused','user')")
            .bind(&other).execute(&mut db).await?;
        sqlx::query("UPDATE user_subscriptions SET user_id=? WHERE id=?")
            .bind(other)
            .bind(&subscription)
            .execute(&mut db)
            .await?;
        let mismatch = serde_json::to_value(store.preview_live_prices(&mut db, source).await?)?;
        let combined = serde_json::json!({"quotes":2,"before_dynamic_discounts":"0.50000000"});
        assert_eq!(
            mismatch["billing_routes"],
            serde_json::json!({"subscription_owner_mismatch":combined})
        );
        sqlx::query("UPDATE user_subscriptions SET deleted_at=1 WHERE id=?")
            .bind(&subscription)
            .execute(&mut db)
            .await?;
        let missing = serde_json::to_value(store.preview_live_prices(&mut db, source).await?)?;
        assert_eq!(
            missing["billing_routes"],
            serde_json::json!({"subscription_unavailable":combined})
        );
        assert_eq!(
            missing,
            serde_json::to_value(store.preview_live_prices(&mut db, source).await?)?
        );
        let counts = &stage.live_cache_audit.as_ref().unwrap().slot_inventory;
        assert_eq!(
            (
                counts.staged_memberships,
                counts.installed_memberships,
                counts.expired_before_install,
                counts.unavailable_target
            ),
            (13, 11, 1, 1)
        );
        assert_eq!(counts.released_after_source_close, 2);
        let recovery = stage
            .live_cache_audit
            .as_ref()
            .unwrap()
            .finalized_after_source_billing;
        assert_eq!(
            (
                recovery.staged,
                recovery.installed,
                recovery.installed_before_media_deadline,
                recovery.released_memberships
            ),
            (5, 5, 1, 5)
        );
        let retained: Vec<String> =
            sqlx::query_scalar("SELECT principal_id FROM live_imported_slots WHERE lease_hash=?")
                .bind(Sha256::digest(b"billed-slot").as_slice())
                .fetch_all(&mut db)
                .await?;
        assert_eq!(retained, ["other-account"]);
        assert_eq!(recovery.installed_with_zero_actual_cost, 1);
        assert_eq!(recovery.installed_without_control_mapping, 3);
        let billed_hash = Sha256::digest(b"fixture-call-4");
        let retained_group: String = sqlx::query_scalar(
            "SELECT group_id FROM live_call_identities WHERE call_hash=? AND closed_ms IS NOT NULL",
        )
        .bind(billed_hash.as_slice())
        .fetch_one(&mut db)
        .await?;
        assert_eq!(retained_group, archived_group);
        let open_hash = hex::encode(Sha256::digest(b"fixture-open-former-group"));
        let open = Record {
            hash: &open_hash,
            source_controller: "proxy",
            user_id: &owner,
            key_id: &owner,
            group_id: Some(&archived_group),
            created_ms: now,
            expires_ms: now + 60_000,
            source_mapping_until_ms: Some(now + 360_000),
            source_account_id: Some(&owner),
            source_lease_hash: None,
            source_lease_until_ms: None,
            closed_ms: None,
            ended_mapping_until_ms: None,
            closed_on_cutover: false,
        };
        assert_eq!(open.install(&mut db).await?, None);
        let revoked_open = Record {
            group_id: Some(&owner),
            key_id: &revoked_id,
            ..open
        };
        assert_eq!(revoked_open.install(&mut db).await?, None);
        let slots: (i64, i64) = sqlx::query_as(
            "SELECT
            (SELECT count(*) FROM live_concurrency_slots WHERE user_id=?1 AND until_ms>?2),
            (SELECT count(*) FROM live_key_concurrency_slots WHERE key_id=?1 AND until_ms>?2)",
        )
        .bind(&owner)
        .bind(now)
        .fetch_one(&mut db)
        .await?;
        // The shared key lease cannot be freed on the basis of a single
        // unmapped call. Verify the exact surviving leases, not just the count.
        assert_eq!(slots, (0, 2));
        let key_slots: Vec<(String, i64)> = sqlx::query_as(
            "SELECT lower(slot),until_ms FROM live_key_concurrency_slots WHERE key_id=? AND until_ms>? ORDER BY until_ms",
        ).bind(&owner).bind(now).fetch_all(&mut db).await?;
        assert_eq!(
            key_slots,
            [
                (hex::encode(Sha256::digest(b"fixture-slot")), now + 45_000),
                (hex::encode(Sha256::digest(b"unmapped-slot")), now + 50_000),
            ]
        );
        assert_eq!(stage.read_frame("next-module")?.as_slice(), b"fixture");
        for (digest, state, end) in expected {
            let row: (String,i64,Option<i64>,Option<i64>,Option<i64>,Option<i64>) = sqlx::query_as(
                "SELECT source_controller,expires_ms,closed_ms,ended_mapping_until_ms,source_mapping_until_ms,source_lease_until_ms
                 FROM live_call_identities WHERE call_hash=?"
            ).bind(hex::decode(digest)?).fetch_one(&mut db).await?;
            let deadlines = match state {
                "observer" if end == now + 300_000 => (end, Some(now), None, None, None),
                "proxy" if end < now => (end, Some(now), None, None, None),
                "pending" => (end, None, Some(now + 600_000), None, None),
                "closed" => (end, Some(now - 500), None, None, None),
                _ => (end, None, None, Some(now + 600_000), Some(now + 50_000)),
            };
            assert_eq!(row.0, state);
            assert_eq!((row.1, row.2, row.3, row.4, row.5), deadlines);
        }
        Ok(())
    }
}
