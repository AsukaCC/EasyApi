//! Compare the old gateway's transient Live controller state to durable Live usage.
//! Recover time-limited control identities separately from financial evidence.
mod identities;
mod leases;
mod pending;
mod slots;
mod tariff;
use super::{archive::open_copy, prompt_cache::Cache, stage::Stage};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, SqliteConnection};
use uuid::Uuid;

const PREFIX: &str = "live:call:";

#[derive(Default, Serialize)]
pub(super) struct Audit {
    pending: UsageCounts,
    observer: UsageCounts,
    proxy: UsageCounts,
    closed: UsageCounts,
    closed_identities: identities::Counts,
    ended_identities: identities::Counts,
    finalized_after_source_billing: identities::RecoveryCounts,
    source_billed_awaiting_close: u64,
    pending_with_unverified_call_id: u64,
    pending_billing_inputs: pending::Counts,
    pub(super) pending_price_preview: Option<serde_json::Value>,
    #[serde(skip)]
    identity_frames: u64,
    active_identities: identities::Counts,
    installed_source_controllers: identities::SourceControllers,
    installed_lease_evidence: identities::LeaseSummary,
    open_call_expiry: OpenCallExpiry,
    billing: BillingEvidence,
    duration: DurationEvidence,
    group_tariff: tariff::Evidence,
    billing_route: RouteEvidence,
    control_binding: BindingCounts,
    controller_owner: OwnerEvidence,
    mapping_expiry: MappingExpiry,
    concurrency_leases: leases::Evidence,
    slot_inventory: slots::Inventory,
    account_rate: AccountRateEvidence,
    billing_fingerprints: BillingFingerprints,
    calls_with_other_key_usage: u64,
    calls_with_other_key_billing_receipt: u64,
    calls_with_non_live_usage_on_same_key: u64,
    calls_with_conflicting_usage_details: u64,
    matched_usage_with_token_or_image_counts: u64,
    matched_usage_with_token_or_image_costs: u64,
    matched_usage_with_video_meter: u64,
    duplicate_scan_entries: u64,
    missing_fields_or_expired: u64,
    invalid_records: u64,
}

#[derive(Default, Serialize)]
struct UsageCounts {
    matched: u64,
    without_usage: u64,
    identity_mismatch: u64,
    multiple_usage_rows: u64,
}

impl UsageCounts {
    fn record(&mut self, row: &UsageMatch) {
        match (row.records, row.matching) {
            (0, _) => self.without_usage += 1,
            (1, 1) => self.matched += 1,
            (1, _) => self.identity_mismatch += 1,
            _ => self.multiple_usage_rows += 1,
        }
    }
}

// Usage and the money-event key can outlive the controller independently.
#[derive(Default, Serialize)]
struct OpenCallCounts {
    #[serde(flatten)]
    usage: UsageCounts,
    matched_with_key: u64,
    key_without_usage: u64,
    key_with_conflicting_usage: u64,
}

impl OpenCallCounts {
    fn record(&mut self, row: &UsageMatch) {
        self.usage.record(row);
        if row.current_fingerprint.is_some() || row.archived_fingerprint.is_some() {
            match (row.records, row.matching) {
                (1, 1) => self.matched_with_key += 1,
                (0, _) => self.key_without_usage += 1,
                _ => self.key_with_conflicting_usage += 1,
            }
        }
    }
}

#[derive(Default, Serialize)]
struct OpenCallExpiry {
    redis_sample_ms: i64,
    latest_unexpired_deadline_ms: Option<i64>,
    unexpired: OpenCallCounts,
    expired: OpenCallCounts,
    unknown_deadline: OpenCallCounts,
}

impl OpenCallExpiry {
    fn record(&mut self, row: &UsageMatch) {
        if row.controller == "closed" {
            return;
        }
        let counts = match row.expires_ms {
            Some(end) if end > self.redis_sample_ms => {
                self.latest_unexpired_deadline_ms = Some(
                    self.latest_unexpired_deadline_ms
                        .map_or(end, |v| v.max(end)),
                );
                &mut self.unexpired
            }
            Some(_) => &mut self.expired,
            None => &mut self.unknown_deadline,
        };
        counts.record(row);
    }
}

// Compare only a single usage row with a verified identity. Current group rates
// and the migration machine's clock say nothing about that session's charge.
#[derive(Default, Serialize)]
struct DurationEvidence {
    within_session_limit: u64,
    outside_session_limit: u64,
    missing_duration: u64,
    unavailable_session_window: u64,
}

impl DurationEvidence {
    fn record(&mut self, window_ms: Option<i64>, duration_ms: Option<i64>) {
        match (window_ms, duration_ms) {
            (None, _) => self.unavailable_session_window += 1,
            (Some(_), None) => self.missing_duration += 1,
            // Go finalizes using sub-millisecond timestamps while its Redis
            // representation truncates both endpoints to Unix milliseconds.
            (Some(limit), Some(duration)) if (0..=limit).contains(&duration) => {
                self.within_session_limit += 1;
            }
            _ => self.outside_session_limit += 1,
        }
    }
}

#[derive(Default, Serialize)]
struct OwnerEvidence {
    consistent: u64,
    missing_field: u64,
    active_without_owner: u64,
    inactive_with_owner: u64,
}

impl OwnerEvidence {
    fn record(&mut self, state: &str, owner: Option<&[u8]>) {
        let active = matches!(state, "proxy" | "observer");
        match owner {
            None => self.missing_field += 1,
            Some([]) if active => self.active_without_owner += 1,
            Some(value) if !active && !value.is_empty() => self.inactive_with_owner += 1,
            Some(_) => self.consistent += 1,
        }
    }
}

#[derive(Default, Serialize)]
struct MappingExpiry {
    closed_with_ttl: u64,
    closed_without_ttl: u64,
    open_without_ttl: u64,
    open_unknown_deadline: u64,
    open_expires_before_deadline: u64,
    open_reaches_deadline: u64,
}

impl MappingExpiry {
    fn record(&mut self, state: &str, now_ms: i64, ttl_ms: i64, deadline: Option<i64>) {
        if state == "closed" {
            if ttl_ms == -1 {
                self.closed_without_ttl += 1;
            } else {
                self.closed_with_ttl += 1;
            }
        } else if ttl_ms == -1 {
            self.open_without_ttl += 1;
        } else if let Some(end) = deadline {
            if i128::from(now_ms) + i128::from(ttl_ms) < i128::from(end) {
                self.open_expires_before_deadline += 1;
            } else {
                self.open_reaches_deadline += 1;
            }
        } else {
            self.open_unknown_deadline += 1;
        }
    }
}

fn redis_time_ms((seconds, micros): (i64, i64)) -> Result<i64> {
    ensure!(
        (0..1_000_000).contains(&micros),
        "invalid source Redis clock"
    );
    seconds
        .checked_mul(1000)
        .and_then(|ms| ms.checked_add(micros / 1000))
        .context("invalid source Redis clock")
}

fn positive_timestamp(value: Option<&str>) -> Option<i64> {
    value?.parse().ok().filter(|ms| *ms > 0)
}

#[derive(Default, Serialize)]
struct BillingEvidence {
    current_table_present: bool,
    archive_table_present: bool,
    matched_usage_with_billing_key: u64,
    matched_usage_without_observed_key: u64,
    unmatched_usage_with_billing_key: u64,
    unmatched_usage_without_observed_key: u64,
}

impl BillingEvidence {
    fn record(&mut self, matched_usage: bool, observed_key: bool) {
        match (matched_usage, observed_key) {
            (true, true) => self.matched_usage_with_billing_key += 1,
            (true, false) => self.matched_usage_without_observed_key += 1,
            (false, true) => self.unmatched_usage_with_billing_key += 1,
            (false, false) => self.unmatched_usage_without_observed_key += 1,
        }
    }
}

#[derive(Default, Serialize)]
struct BillingFingerprints {
    only_current: u64,
    only_archive: u64,
    both_equal: u64,
    both_conflict: u64,
}

impl BillingFingerprints {
    fn record(&mut self, current: Option<&str>, archived: Option<&str>) {
        match (current, archived) {
            (Some(a), Some(b)) if a.trim() == b.trim() => self.both_equal += 1,
            (Some(_), Some(_)) => self.both_conflict += 1,
            (Some(_), None) => self.only_current += 1,
            (None, Some(_)) => self.only_archive += 1,
            (None, None) => {}
        }
    }
}

// NUMERIC(10,4) in usage_logs rounds the account's frozen multiplier. NULL on
// the usage row is the upstream legacy convention for a multiplier of one.
#[derive(Default, Serialize)]
struct AccountRateEvidence {
    matched_usage_same_rate: u64,
    matched_usage_different_rate: u64,
    matched_usage_without_snapshot_rate: u64,
    matched_usage_invalid_snapshot_rate: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AccountRateMatch {
    Missing,
    Invalid,
    Same,
    Different,
}

impl AccountRateMatch {
    fn compare(snapshot: Option<&str>, actual: Option<&str>) -> Self {
        use bigdecimal::{BigDecimal, RoundingMode};
        use std::str::FromStr;
        let Some(rate) = snapshot else {
            return Self::Missing;
        };
        // The fixed gateway clamps negative overrides to one. Bound the
        // source decimal before expanding its exponent for the NUMERIC column.
        let Some(expected) = (rate.len() <= 512)
            .then(|| BigDecimal::from_str(rate).ok())
            .flatten()
            .filter(|n| n.fractional_digit_count().unsigned_abs() <= 512)
        else {
            return Self::Invalid;
        };
        let expected = if expected < 0 {
            1.into()
        } else {
            expected.with_scale_round(4, RoundingMode::HalfUp)
        };
        if actual
            .and_then(|s| BigDecimal::from_str(s).ok())
            .is_some_and(|rate| rate == expected)
        {
            Self::Same
        } else {
            Self::Different
        }
    }
}

impl AccountRateEvidence {
    fn record(&mut self, result: AccountRateMatch) {
        match result {
            AccountRateMatch::Missing => self.matched_usage_without_snapshot_rate += 1,
            AccountRateMatch::Invalid => self.matched_usage_invalid_snapshot_rate += 1,
            AccountRateMatch::Same => self.matched_usage_same_rate += 1,
            AccountRateMatch::Different => self.matched_usage_different_rate += 1,
        }
    }
}

// The entry group can differ from the selected billing group. Compare the
// frozen billing route only, without copying the full rate plan into the audit.
#[derive(Serialize)]
struct BillingRoute {
    group_id: Uuid,
    subscription_id: Option<Uuid>,
    billing_type: i8,
}

impl BillingRoute {
    fn from_snapshot(value: &serde_json::Value) -> Option<Self> {
        // Go decodes absent and null scalars into their zero values. A
        // malformed field still prevents the source from loading the snapshot.
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Snapshot {
            #[serde(rename = "GroupID")]
            group: Uuid,
            #[serde(rename = "SubscriptionID")]
            subscription: Option<String>,
            subscription_type: Option<String>,
            billing_type: Option<i8>,
        }
        let snapshot = Snapshot::deserialize(value).ok()?;
        // Retain the audit's rejection of unrecognized stored types. For the
        // two known values RecordUsage derives the actual route independently.
        if !matches!(snapshot.billing_type, None | Some(0 | 1)) {
            return None;
        }
        let subscription_id = snapshot
            .subscription
            .filter(|s| !s.is_empty())
            .map(|id| Uuid::parse_str(&id))
            .transpose()
            .ok()?;
        let uses_subscription = subscription_id.is_some()
            && snapshot.subscription_type.as_deref() == Some("subscription");
        Some(Self {
            group_id: snapshot.group,
            subscription_id,
            billing_type: i8::from(uses_subscription),
        })
    }
}

#[derive(Default, Serialize)]
struct RouteEvidence {
    valid_snapshots: u64,
    missing_snapshots: u64,
    invalid_snapshots: u64,
    matched_usage_same_route: u64,
    matched_usage_different_route: u64,
    matched_usage_same_legacy_route: u64,
    matched_usage_different_legacy_route: u64,
}

// The fixed reader maps a missing Redis subscription_id to the empty Go string.
// A present but corrupt billing_snapshot is a decode failure, not a legacy call.
fn legacy_subscription(snapshot: Option<&[u8]>, subscription: Option<&[u8]>) -> Option<String> {
    if present_snapshot(snapshot).is_some() {
        return None;
    }
    match subscription {
        None | Some(b"") => Some(String::new()),
        Some(raw) => Some(
            Uuid::parse_str(std::str::from_utf8(raw).ok()?)
                .ok()?
                .to_string(),
        ),
    }
}

fn present_snapshot(snapshot: Option<&[u8]>) -> Option<&[u8]> {
    snapshot.filter(|raw| !std::str::from_utf8(raw).is_ok_and(|s| s.trim().is_empty()))
}

impl RouteEvidence {
    fn read(
        &mut self,
        raw: Option<&[u8]>,
    ) -> (Option<BillingRoute>, Option<String>, Option<tariff::Tariff>) {
        let Some(raw) = present_snapshot(raw) else {
            self.missing_snapshots += 1;
            return (None, None, None);
        };
        let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(raw) else {
            self.invalid_snapshots += 1;
            return (None, None, None);
        };
        // Only project the rate scalar, not the snapshot's complete pricing plan.
        let rate = parsed
            .get("AccountRateMultiplier")
            .map(|value| match value {
                // Decoding null into the fresh Go float field leaves its zero value.
                serde_json::Value::Null => "0".to_owned(),
                serde_json::Value::Number(n) => n.to_string(),
                _ => String::new(),
            });
        match BillingRoute::from_snapshot(&parsed) {
            Some(route) => {
                self.valid_snapshots += 1;
                // Omitted numeric fields in a decoded Go snapshot are zero.
                let rate = rate.unwrap_or_else(|| "0".into());
                (Some(route), Some(rate), Some(tariff::Tariff::read(&parsed)))
            }
            _ => {
                self.invalid_snapshots += 1;
                (None, rate, None)
            }
        }
    }
}

#[derive(Default, Serialize)]
struct BindingCounts {
    same_binding: u64,
    different_user: u64,
    different_group: u64,
    missing_or_deleted_key: u64,
    unknown_entry_group: u64,
}

#[derive(Serialize)]
struct Identity<'a> {
    hash: &'a str,
    route: Option<BillingRoute>,
    legacy_subscription: Option<String>,
    tariff: Option<tariff::Tariff>,
    account_rate_snapshot: Option<String>,
    controller: &'a str,
    #[serde(skip)]
    control_account: &'a str,
    control_user: &'a str,
    control_key: &'a str,
    entry_group: Option<&'a str>,
    entry_group_known: bool,
    user_id: Uuid,
    api_key_id: Uuid,
    account_id: Uuid,
    #[serde(skip)]
    created_ms: Option<i64>,
    window_ms: Option<i64>,
    expires_ms: Option<i64>,
}

#[derive(sqlx::FromRow)]
#[cfg_attr(test, derive(Default))]
struct UsageMatch {
    hash: String,
    controller: String,
    key_owner_matches: Option<bool>,
    key_deleted_after_usage: bool,
    group_matches: Option<bool>,
    shadow_account: bool,
    openai_forwarding: Option<String>,
    hydrated_snapshot: Option<String>,
    records: i64,
    matching: i64,
    usage_id: Option<String>,
    zero_token_image_meters: Option<bool>,
    zero_token_image_costs: Option<bool>,
    video_meter_present: bool,
    other_key_usage: bool,
    other_key_billing_receipt: bool,
    non_live_usage_on_same_key: bool,
    current_fingerprint: Option<String>,
    archived_fingerprint: Option<String>,
    same_route: Option<bool>,
    same_legacy_route: Option<bool>,
    tariff: Option<String>,
    base_cost: Option<String>,
    paid_cost: Option<String>,
    logged_multiplier: Option<String>,
    account_rate_snapshot: Option<String>,
    logged_account_rate: Option<String>,
    window_ms: Option<i64>,
    expires_ms: Option<i64>,
    duration_ms: Option<i64>,
    usage_created_us: Option<i64>,
    requested_model: Option<String>,
    upstream_model: Option<String>,
    account_rate: Option<String>,
    account_stats_cost: Option<String>,
    account_points: Option<String>,
    logged_group: Option<String>,
    logged_subscription: Option<String>,
    logged_billing_type: Option<i64>,
    logged_model: Option<String>,
    logged_inbound: Option<String>,
    live_upstream: Option<bool>,
}

impl UsageMatch {
    // billLiveCall logs the original recorded model even when an account
    // forwards that model for pricing. Its optional ingress is trimmed by Go.
    fn matches_call_details(&self, model: Option<&[u8]>, inbound: Option<&[u8]>) -> bool {
        let Ok(inbound) = std::str::from_utf8(inbound.unwrap_or_default()) else {
            return false;
        };
        let inbound = inbound.trim();
        let Ok(model) = std::str::from_utf8(model.unwrap_or_default()) else {
            return false;
        };
        // Older logs can lack requested_model. The fixed Live writer supplies
        // the trimmed call model and never supplies a separate upstream model.
        self.live_upstream == Some(true)
            && self.logged_model.as_deref() == Some(model)
            && self
                .requested_model
                .as_deref()
                .is_none_or(|name| name == model.trim())
            && self.upstream_model.is_none()
            && self.logged_inbound.as_deref() == (!inbound.is_empty()).then_some(inbound)
    }

    fn account_rate(&self) -> AccountRateMatch {
        AccountRateMatch::compare(
            self.account_rate_snapshot.as_deref(),
            self.logged_account_rate.as_deref(),
        )
    }

    fn consistent_billing_key(&self) -> bool {
        let mut fingerprints = self
            .current_fingerprint
            .as_deref()
            .into_iter()
            .chain(self.archived_fingerprint.as_deref())
            .map(str::trim);
        let Some(first) = fingerprints.next().filter(|s| !s.is_empty()) else {
            return false;
        };
        !self.other_key_usage
            && !self.other_key_billing_receipt
            && !self.non_live_usage_on_same_key
            && fingerprints.all(|other| other == first)
    }

    // RecordUsage committed the terminal usage and its dedup identity before
    // MarkLiveCallClosed. Recover only the interrupted close, never the debit.
    fn terminal_receipt(&self, start_ms: Option<i64>, now_ms: i64) -> bool {
        let (Some(start), Some(end), Some(billed), Some(duration)) = (
            start_ms,
            self.expires_ms,
            self.usage_created_us.map(|us| us.div_euclid(1000)),
            self.duration_ms,
        ) else {
            return false;
        };
        // session.ended and loss of the Live lease can finalize before the
        // maximum media deadline. The usage cannot span time after it was logged.
        self.controller != "closed"
            && start > 0
            && end > start
            && (start..=now_ms).contains(&billed)
            && (0..=end.min(billed) - start).contains(&duration)
            && (self.key_owner_matches == Some(true)
                || (self.key_deleted_after_usage && self.same_route == Some(true)))
            && self.same_route.or(self.same_legacy_route) == Some(true)
            && self.records == 1
            && self.matching == 1
            && self.zero_token_image_meters == Some(true)
            && self.zero_token_image_costs == Some(true)
            && !self.video_meter_present
            && matches!(
                self.account_rate(),
                AccountRateMatch::Same | AccountRateMatch::Missing
            )
            && self.consistent_billing_key()
    }
}

fn controller<'a>(value: &str, audit: &'a mut Audit) -> Option<&'a mut UsageCounts> {
    match value {
        "pending" => Some(&mut audit.pending),
        "observer" => Some(&mut audit.observer),
        "proxy" => Some(&mut audit.proxy),
        "closed" => Some(&mut audit.closed),
        _ => None,
    }
}

pub(super) async fn audit(
    pg: &mut PgConnection,
    cache: &mut Cache,
    stage: &mut Stage,
) -> Result<Audit> {
    // SCAN may yield a key more than once. Keep the digests on disk so RAM does
    // not grow with the number of calls. Only counters survive this invocation.
    let scratch = tempfile::NamedTempFile::new()?;
    let mut seen = open_copy(scratch.path()).await?;
    sqlx::query("CREATE TABLE seen(digest BLOB PRIMARY KEY) WITHOUT ROWID")
        .execute(&mut seen)
        .await?;
    slots::initialize(&mut seen).await?;
    let mut audit = Audit::default();
    let (seconds, micros): (i64, i64) = redis::cmd("TIME")
        .query_async(&mut cache.0)
        .await
        .ok()
        .context("cannot sample source Redis clock")?;
    audit.open_call_expiry.redis_sample_ms = redis_time_ms((seconds, micros))?;
    (
        audit.billing.current_table_present,
        audit.billing.archive_table_present,
    ) = sqlx::query_as(
        "SELECT to_regclass('public.usage_billing_dedup') IS NOT NULL,
                to_regclass('public.usage_billing_dedup_archive') IS NOT NULL",
    )
    .fetch_one(&mut *pg)
    .await?;
    // Some supported snapshots lack one or both billing tables. Only fixed
    // schema names enter this query; source identity values remain parameters.
    let receipt_queries = |present, table| {
        if present {
            (
                format!(
                    "(SELECT k.request_fingerprint FROM public.{table} k WHERE k.request_id=c.hash AND k.api_key_id=c.api_key_id)"
                ),
                format!(
                    "EXISTS(SELECT 1 FROM public.{table} k WHERE k.request_id=c.hash AND k.api_key_id<>c.api_key_id)"
                ),
            )
        } else {
            ("NULL::text".to_owned(), "false".to_owned())
        }
    };
    let (current, other_current) =
        receipt_queries(audit.billing.current_table_present, "usage_billing_dedup");
    let (archived, other_archived) = receipt_queries(
        audit.billing.archive_table_present,
        "usage_billing_dedup_archive",
    );
    let video = super::archive::video_meter_sql(pg).await?;
    let hydration = include_str!("live_cache/hydrate.sql");
    let comparison = format!("SELECT c.hash,c.controller,
            CASE WHEN k.deleted_at IS NULL THEN k.user_id::text=c.control_user END AS key_owner_matches,
            coalesce(k.user_id::text=c.control_user AND k.deleted_at>=max(u.created_at),false)
                AS key_deleted_after_usage,
            a.parent_account_id IS NOT NULL AS shadow_account,
            CASE WHEN a.platform='openai' AND (a.parent_account_id IS NULL OR parent.id IS NOT NULL)
                THEN coalesce(a.credentials->'model_forwarding','{{}}'::jsonb)::text END AS openai_forwarding,
            {hydration} AS hydrated_snapshot,
            CASE WHEN k.deleted_at IS NULL AND c.entry_group_known THEN k.group_id::text IS NOT DISTINCT FROM c.entry_group END AS group_matches,
            max(u.id::text) AS usage_id,
            bool_and(u.input_tokens=0 AND u.output_tokens=0 AND u.cache_creation_tokens=0 AND u.cache_read_tokens=0
                AND u.cache_creation_5m_tokens=0 AND u.cache_creation_1h_tokens=0
                AND u.cache_creation_30m_tokens=0 AND u.cache_creation_12h_tokens=0
                AND u.image_count=0 AND u.image_input_tokens=0 AND u.image_output_tokens=0) AS zero_token_image_meters,
            bool_and(u.input_cost=0 AND u.output_cost=0 AND u.cache_creation_cost=0 AND u.cache_read_cost=0
                AND u.image_input_cost=0 AND u.image_output_cost=0) AS zero_token_image_costs,
            bool_or(({video}) IS NOT NULL) AS video_meter_present,
            count(u.id) AS records, count(u.id) FILTER (WHERE u.session_id=c.hash
            AND u.user_id=c.user_id AND u.account_id=c.account_id) AS matching,
            EXISTS(SELECT 1 FROM public.usage_logs other WHERE other.request_id=c.hash AND other.request_type=5
                AND other.api_key_id IS DISTINCT FROM c.api_key_id) AS other_key_usage,
            EXISTS(SELECT 1 FROM public.usage_logs other WHERE other.request_id=c.hash AND other.api_key_id=c.api_key_id
                AND other.request_type IS DISTINCT FROM 5) AS non_live_usage_on_same_key,
            ({other_current} OR {other_archived}) AS other_key_billing_receipt,
            {current} AS current_fingerprint, {archived} AS archived_fingerprint, c.window_ms, c.expires_ms, max(u.duration_ms)::bigint AS duration_ms,
            (extract(epoch FROM max(u.created_at))*1000000)::bigint AS usage_created_us,
            max(u.requested_model) AS requested_model, max(u.upstream_model) AS upstream_model,
            max(u.account_rate_multiplier)::text AS account_rate, max(u.account_stats_cost)::text AS account_stats_cost,
            max(coalesce(u.account_stats_cost,u.total_cost)*coalesce(u.account_rate_multiplier,1))::text AS account_points,
            max(u.group_id::text) AS logged_group, max(u.subscription_id::text) AS logged_subscription,
            max(u.billing_type)::bigint AS logged_billing_type, max(u.model) AS logged_model, max(u.inbound_endpoint) AS logged_inbound,
            bool_and(u.upstream_endpoint='/backend-api/codex/realtime/calls') AS live_upstream,
            c.tariff::text AS tariff, max(u.total_cost)::text AS base_cost, max(u.actual_cost)::text AS paid_cost,
            max(u.rate_multiplier)::text AS logged_multiplier,
            c.account_rate_snapshot, max(coalesce(u.account_rate_multiplier,1))::text AS logged_account_rate,
            CASE WHEN c.route IS NOT NULL THEN bool_and(u.group_id::text IS NOT DISTINCT FROM (c.route->>'group_id')
                AND u.subscription_id::text IS NOT DISTINCT FROM (c.route->>'subscription_id')
                AND u.billing_type = (c.route->>'billing_type')::smallint) END AS same_route,
            CASE WHEN g.id IS NOT NULL AND a.id IS NOT NULL AND (c.legacy_subscription='' OR s.id IS NOT NULL)
                THEN bool_and(u.group_id IS NOT DISTINCT FROM g.id AND u.subscription_id IS NOT DISTINCT FROM s.id
                    AND u.billing_type=CASE WHEN s.id IS NOT NULL AND g.subscription_type='subscription' THEN 1 ELSE 0 END)
                END AS same_legacy_route
         FROM jsonb_to_recordset($1::jsonb) AS c(hash text,controller text,user_id uuid,api_key_id uuid,account_id uuid,window_ms bigint,expires_ms bigint,route jsonb, legacy_subscription text, tariff jsonb,account_rate_snapshot text, control_user text, control_key text, entry_group text, entry_group_known boolean)
         LEFT JOIN public.api_keys k ON k.id=c.api_key_id AND k.id::text=c.control_key
         LEFT JOIN public.groups g ON c.legacy_subscription IS NOT NULL AND k.user_id::text=c.control_user AND k.deleted_at IS NULL
             AND g.id=k.group_id AND g.deleted_at IS NULL
         LEFT JOIN public.accounts a ON a.id=c.account_id AND a.deleted_at IS NULL
         LEFT JOIN public.accounts parent ON parent.id=a.parent_account_id AND parent.deleted_at IS NULL
             AND parent.platform='openai' AND parent.type='oauth' AND parent.parent_account_id IS NULL
         LEFT JOIN public.user_subscriptions s ON s.id=nullif(c.legacy_subscription,'')::uuid AND s.user_id=k.user_id AND s.deleted_at IS NULL
         LEFT JOIN public.usage_logs u ON u.request_id=c.hash AND u.api_key_id=c.api_key_id AND u.request_type=5
         GROUP BY c.hash,c.api_key_id,c.controller,c.window_ms,c.expires_ms,c.route,c.legacy_subscription,c.tariff,c.account_rate_snapshot,c.control_user,c.entry_group,c.entry_group_known,k.id,k.user_id,k.group_id,g.id,a.id,parent.id,s.id",
    );
    let mut cursor = 0;
    loop {
        let (next, keys) = cache.scan_keys("live:call:*", cursor).await?;
        for chunk in keys.chunks(128) {
            let unique = unique_keys(&mut seen, chunk, &mut audit).await?;
            if !unique.is_empty() {
                inspect(
                    pg,
                    cache,
                    &mut seen,
                    &unique,
                    &comparison,
                    &mut audit,
                    stage,
                )
                .await?;
            }
        }
        if next == 0 {
            break;
        }
        cursor = next;
    }
    audit.slot_inventory = slots::inventory(cache, &mut seen, stage).await?;
    seen.close().await?;
    Ok(audit)
}

async fn unique_keys<'a>(
    seen: &mut SqliteConnection,
    keys: &'a [String],
    audit: &mut Audit,
) -> Result<Vec<&'a str>> {
    let mut tx = seen.begin().await?;
    let mut unique = Vec::new();
    for key in keys {
        let inserted = sqlx::query("INSERT INTO seen(digest) VALUES(?) ON CONFLICT DO NOTHING")
            .bind(Sha256::digest(key.as_bytes()).to_vec())
            .execute(&mut *tx)
            .await?;
        if inserted.rows_affected() == 0 {
            audit.duplicate_scan_entries += 1;
        } else if key.strip_prefix(PREFIX).is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }) {
            unique.push(key.as_str());
        } else {
            audit.invalid_records += 1;
        }
    }
    tx.commit().await?;
    Ok(unique)
}

async fn inspect(
    pg: &mut PgConnection,
    cache: &mut Cache,
    seen: &mut SqliteConnection,
    keys: &[&str],
    comparison: &str,
    audit: &mut Audit,
    stage: &mut Stage,
) -> Result<()> {
    let (now_ms, rows) = leases::snapshot(cache, keys).await?;
    let mut identities = Vec::new();
    let mut samples = std::collections::HashMap::new();
    let mut lease_rows = Vec::new();
    let mut observed_leases = Vec::new();
    for (key, sample) in keys.iter().zip(&rows) {
        let (row, ttl) = (&sample.fields, sample.ttl);
        if ttl == -2 || row.iter().all(Option::is_none) {
            audit.missing_fields_or_expired += 1;
            continue;
        }
        let [
            state,
            user,
            api_key,
            account,
            start,
            end,
            snapshot,
            entry,
            lease,
            owner,
            call_id,
            subscription_id,
            model,
            inbound_endpoint,
            user_agent,
            ip_address,
        ] = row;
        if let Some(id) = lease.as_deref().filter(|id| !id.is_empty()) {
            observed_leases.push(id);
        }
        let [state, user, api_key, account, start, end] =
            [state, user, api_key, account, start, end]
                .map(|f| f.as_deref().and_then(|v| std::str::from_utf8(v).ok()));
        let state = state.unwrap_or("");
        let [Some(user), Some(api_key), Some(account)] = [user, api_key, account] else {
            audit.invalid_records += 1;
            continue;
        };
        let ids = [user, api_key, account].map(Uuid::parse_str);
        if let [Ok(user_id), Ok(api_key_id), Ok(account_id)] = ids
            && controller(state, audit).is_some()
        {
            audit.controller_owner.record(state, owner.as_deref());
            let expires_ms = positive_timestamp(end);
            audit.mapping_expiry.record(state, now_ms, ttl, expires_ms);
            let (route, account_rate_snapshot, tariff) =
                audit.billing_route.read(snapshot.as_deref());
            // The ingress group may differ from the frozen billing group. An
            // explicitly empty Go string is an ungrouped identity, unlike a lost field.
            let entry_group = entry
                .as_deref()
                .and_then(|v| std::str::from_utf8(v).ok())
                .filter(|v| Uuid::parse_str(v).is_ok());
            let entry_group_known = entry_group.is_some() || entry.as_deref() == Some(b"");
            let slot_evidence = audit.concurrency_leases.for_controller(state.as_bytes());
            let slot = if let Some(lease) = lease.as_deref().filter(|id| !id.is_empty()) {
                lease_rows.push(leases::Lease {
                    lease,
                    user: user.as_bytes(),
                    api_key: api_key.as_bytes(),
                    account: account.as_bytes(),
                });
                sample
                    .lease_deadline(slot_evidence, now_ms)?
                    .map(|until| (lease, until))
            } else {
                slot_evidence.missing_lease_id += 1;
                None
            };
            let created_ms = positive_timestamp(start);
            let window_ms = created_ms
                .zip(expires_ms)
                .filter(|(start, end)| end >= start)
                .map(|(start, end)| end - start);
            let identity = Identity {
                control_account: account,
                control_user: user,
                control_key: api_key,
                entry_group,
                entry_group_known,
                hash: &key[PREFIX.len()..],
                route,
                legacy_subscription: legacy_subscription(
                    snapshot.as_deref(),
                    subscription_id.as_deref(),
                ),
                tariff,
                account_rate_snapshot,
                controller: state,
                user_id,
                api_key_id,
                account_id,
                created_ms,
                window_ms,
                expires_ms,
            };
            samples.insert(
                identity.hash,
                (
                    identities.len(),
                    identities::ControlSample {
                        call_id: call_id.as_deref(),
                        owner: owner.as_deref(),
                        ttl_ms: ttl,
                        slot,
                        lease: lease.as_deref(),
                        pending: None,
                    },
                    pending::Fields {
                        snapshot: snapshot.as_deref(),
                        subscription: subscription_id.as_deref(),
                        model: model.as_deref(),
                        endpoint: inbound_endpoint.as_deref(),
                        agent: user_agent.as_deref(),
                        ip: ip_address.as_deref(),
                        lease: lease.as_deref(),
                    },
                ),
            );
            identities.push(identity);
        } else {
            audit.invalid_records += 1;
        }
    }
    slots::remember(seen, &lease_rows, &observed_leases).await?;
    if identities.is_empty() {
        return Ok(());
    }
    // The fixed gateway finalizes using a background context with CallHash as
    // both request ID and session ID. Use the source's existing request index.
    let matches: Vec<UsageMatch> = sqlx::query_as(comparison)
        .bind(serde_json::to_string(&identities)?)
        .fetch_all(pg)
        .await?;
    ensure!(
        matches.len() == identities.len(),
        "incomplete historical Live usage comparison"
    );
    for row in matches {
        let (index, mut sample, fields) = samples
            .remove(row.hash.as_str())
            .context("unexpected Live usage comparison identity")?;
        let identity = &identities[index];
        let details_match = row.matches_call_details(fields.model, fields.endpoint);
        let receipt = if details_match && row.terminal_receipt(identity.created_ms, now_ms) {
            Some(identities::Receipt {
                usage_id: row
                    .usage_id
                    .as_deref()
                    .context("missing Live usage identity")?,
                account: identity.control_account,
                billing_group: row
                    .logged_group
                    .as_deref()
                    .context("missing Live usage group")?,
                subscription: row.logged_subscription.as_deref(),
                billing_type: row
                    .logged_billing_type
                    .context("missing Live funding route")?,
                model: row
                    .logged_model
                    .as_deref()
                    .context("missing Live usage model")?,
                inbound: row.logged_inbound.as_deref(),
                fingerprint: row
                    .current_fingerprint
                    .as_deref()
                    .or(row.archived_fingerprint.as_deref())
                    .context("missing Live billing fingerprint")?,
                duration_ms: row.duration_ms.context("missing Live receipt duration")?,
                usage_us: row.usage_created_us.context("missing Live usage time")?,
                requested_model: row.requested_model.as_deref(),
                upstream_model: row.upstream_model.as_deref(),
                pricing: identities::UsagePricing {
                    user_rate: row
                        .logged_multiplier
                        .as_deref()
                        .context("missing Live user rate")?,
                    account_rate: row.account_rate.as_deref(),
                    account_stats_cost: row.account_stats_cost.as_deref(),
                    account_points: row
                        .account_points
                        .as_deref()
                        .context("missing Live account points")?,
                },
                base_cost: row
                    .base_cost
                    .as_deref()
                    .context("missing Live receipt cost")?,
                paid_cost: row
                    .paid_cost
                    .as_deref()
                    .context("missing Live receipt charge")?,
            })
        } else {
            None
        };
        if identity.controller != "closed" {
            sample.pending = Some(fields.capture(identity, &row, &audit.billing, now_ms));
        }
        audit.collect_identity(stage, identity, sample, now_ms, receipt)?;
        audit.calls_with_other_key_billing_receipt += u64::from(row.other_key_billing_receipt);
        audit.calls_with_other_key_usage += u64::from(row.other_key_usage);
        audit.calls_with_non_live_usage_on_same_key += u64::from(row.non_live_usage_on_same_key);
        match (row.key_owner_matches, row.group_matches) {
            (None, _) => audit.control_binding.missing_or_deleted_key += 1,
            (Some(false), _) => audit.control_binding.different_user += 1,
            (Some(true), None) => audit.control_binding.unknown_entry_group += 1,
            (Some(true), Some(false)) => audit.control_binding.different_group += 1,
            (Some(true), Some(true)) => audit.control_binding.same_binding += 1,
        }
        let matched = row.records == 1 && row.matching == 1;
        if matched {
            audit.matched_usage_with_video_meter += u64::from(row.video_meter_present);
            audit.matched_usage_with_token_or_image_counts +=
                u64::from(row.zero_token_image_meters != Some(true));
            audit.matched_usage_with_token_or_image_costs +=
                u64::from(row.zero_token_image_costs != Some(true));
            audit.calls_with_conflicting_usage_details += u64::from(!details_match);
            match row.same_legacy_route {
                Some(true) => audit.billing_route.matched_usage_same_legacy_route += 1,
                Some(false) => audit.billing_route.matched_usage_different_legacy_route += 1,
                None => {}
            }
            audit.group_tariff.record(
                row.same_route,
                row.duration_ms,
                row.tariff
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?,
                row.base_cost.as_deref().context("missing Live base cost")?,
                row.paid_cost
                    .as_deref()
                    .context("missing Live actual cost")?,
                row.logged_multiplier
                    .as_deref()
                    .filter(|_| details_match && row.consistent_billing_key()),
            )?;
            audit.duration.record(row.window_ms, row.duration_ms);
            audit.account_rate.record(row.account_rate());
            match row.same_route {
                Some(true) => audit.billing_route.matched_usage_same_route += 1,
                Some(false) => audit.billing_route.matched_usage_different_route += 1,
                None => {}
            }
        }
        audit.billing.record(
            matched,
            row.current_fingerprint.is_some() || row.archived_fingerprint.is_some(),
        );
        audit.billing_fingerprints.record(
            row.current_fingerprint.as_deref(),
            row.archived_fingerprint.as_deref(),
        );
        let counts =
            controller(&row.controller, audit).context("invalid historical Live controller")?;
        counts.record(&row);
        audit.open_call_expiry.record(&row);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{UsageMatch, legacy_subscription};

    #[test]
    fn terminal_usage_retains_original_model_and_trimmed_ingress() {
        let mut usage = UsageMatch {
            logged_model: Some("original-model".into()),
            logged_inbound: Some("/v1/live".into()),
            live_upstream: Some(true),
            ..Default::default()
        };
        let model = Some(b"original-model".as_slice());
        assert!(usage.matches_call_details(model, Some("　/v1/live ".as_bytes())));
        assert!(!usage.matches_call_details(Some(b"price-model"), Some(b"/v1/live")));
        assert!(!usage.matches_call_details(model, Some(b"/live")));
        usage.logged_inbound = None;
        assert!(usage.matches_call_details(model, None));
        assert!(usage.matches_call_details(model, Some(b" ")));
        assert!(!usage.matches_call_details(model, Some(&[0xff])));
        usage.requested_model = Some("original-model".into());
        assert!(usage.matches_call_details(model, None));
        usage.requested_model = Some("mapped-price-model".into());
        assert!(!usage.matches_call_details(model, None));
        usage.requested_model = None;
        usage.upstream_model = Some("upstream-model".into());
        assert!(!usage.matches_call_details(model, None));
        usage.upstream_model = None;
        usage.live_upstream = Some(false);
        assert!(!usage.matches_call_details(model, None));
        usage.live_upstream = None;
        assert!(!usage.matches_call_details(model, None));
    }

    #[test]
    fn only_an_absent_snapshot_uses_the_legacy_subscription() {
        let id = "01234567-89ab-4cde-8abc-0123456789ab";
        assert_eq!(legacy_subscription(None, None).as_deref(), Some(""));
        assert_eq!(
            legacy_subscription(Some(b"  "), Some(id.as_bytes())).as_deref(),
            Some(id)
        );
        assert_eq!(legacy_subscription(None, Some(b"broken")), None);
        assert_eq!(
            legacy_subscription(Some("　".as_bytes()), None).as_deref(),
            Some("")
        );
        assert_eq!(legacy_subscription(Some(&[0xff]), None), None);
        assert_eq!(legacy_subscription(Some(b"{"), Some(b"")), None);
        assert_eq!(legacy_subscription(Some(b"null"), None), None);
    }

    #[test]
    fn compare_the_billed_route_from_the_frozen_group_and_subscription() {
        use serde_json::{Value, json};
        let group = uuid::Uuid::now_v7();
        let subscription = uuid::Uuid::now_v7();
        for (kind, id, stored, expected) in [
            ("standard", Some(subscription), 1, 0),
            ("subscription", Some(subscription), 0, 1),
            ("subscription", None, 1, 0),
        ] {
            let raw = json!({"GroupID":group,"BillingType":stored,"SubscriptionType":kind,"SubscriptionID":id});
            let route = super::BillingRoute::from_snapshot(&raw).unwrap();
            assert_eq!(
                (route.group_id, route.subscription_id, route.billing_type),
                (group, id, expected)
            );
        }
        let raw = json!({"GroupID":group});
        assert_eq!(
            super::BillingRoute::from_snapshot(&raw)
                .unwrap()
                .billing_type,
            0
        );
        for (field, value) in [
            ("SubscriptionID", json!("bad")),
            ("SubscriptionType", json!(1)),
            ("BillingType", json!("1")),
            ("GroupID", Value::Null),
        ] {
            let mut malformed = raw.clone();
            malformed[field] = value;
            assert!(super::BillingRoute::from_snapshot(&malformed).is_none());
        }
    }

    #[test]
    fn frozen_account_rate_defaults_to_zero_and_requires_a_number() {
        let mut routes = super::RouteEvidence::default();
        let mut snapshot = serde_json::json!({"GroupID":"00000000-0000-4000-8000-000000000001",
            "SubscriptionID":"","BillingType":0});
        for (value, expected) in [
            (None, super::AccountRateMatch::Same),
            (Some(serde_json::Value::Null), super::AccountRateMatch::Same),
            (
                Some(serde_json::json!("0")),
                super::AccountRateMatch::Invalid,
            ),
        ] {
            if let Some(value) = value {
                snapshot["AccountRateMultiplier"] = value;
            }
            let raw = serde_json::to_vec(&snapshot).unwrap();
            let (route, rate, _) = routes.read(Some(&raw));
            assert!(route.is_some());
            assert_eq!(
                super::AccountRateMatch::compare(rate.as_deref(), Some("0.0000")),
                expected
            );
        }
    }

    #[test]
    fn recovery_requires_consistent_source_receipts() {
        let receipt = || UsageMatch {
            controller: "pending".into(),
            key_owner_matches: Some(true),
            records: 1,
            matching: 1,
            zero_token_image_meters: Some(true),
            zero_token_image_costs: Some(true),
            archived_fingerprint: Some("fixture".into()),
            account_rate_snapshot: Some("0".into()),
            logged_account_rate: Some("0.0000".into()),
            same_route: Some(true),
            window_ms: Some(100),
            expires_ms: Some(110),
            duration_ms: Some(100),
            usage_created_us: Some(120_999),
            ..Default::default()
        };
        assert!(receipt().terminal_receipt(Some(10), 130));
        let revoked = UsageMatch {
            key_owner_matches: None,
            key_deleted_after_usage: true,
            ..receipt()
        };
        assert!(revoked.terminal_receipt(Some(10), 130));
        assert!(
            !UsageMatch {
                same_route: None,
                same_legacy_route: Some(true),
                ..revoked
            }
            .terminal_receipt(Some(10), 130)
        );
        for (current, can_close) in [("  fixture　", true), ("fi xture", false), ("", false)] {
            assert_eq!(
                UsageMatch {
                    current_fingerprint: Some(current.into()),
                    ..receipt()
                }
                .terminal_receipt(Some(10), 130),
                can_close
            );
        }
        for (frozen, can_close) in [(true, false), (false, true)] {
            assert_eq!(
                UsageMatch {
                    account_rate_snapshot: frozen.then(|| "0".into()),
                    same_route: frozen.then_some(true),
                    same_legacy_route: (!frozen).then_some(true),
                    logged_account_rate: Some("1.0000".into()),
                    ..receipt()
                }
                .terminal_receipt(Some(10), 130),
                can_close
            );
        }

        assert!(
            UsageMatch {
                same_route: None,
                same_legacy_route: Some(true),
                ..receipt()
            }
            .terminal_receipt(Some(10), 130)
        );
        for (snapshot, logged, can_close) in [
            ("1.23455", "1.2346", true),
            ("1.23455", "1.2345", false),
            ("0", "0.0000", true),
            ("0", "1", false),
            ("-2", "1", true),
            ("invalid", "1", false),
            ("1e9999999", "1", false),
        ] {
            let row = UsageMatch {
                account_rate_snapshot: Some(snapshot.into()),
                logged_account_rate: Some(logged.into()),
                ..receipt()
            };
            assert_eq!(row.terminal_receipt(Some(10), 130), can_close);
        }
        let early = UsageMatch {
            expires_ms: Some(200),
            window_ms: Some(190),
            ..receipt()
        };
        assert!(early.terminal_receipt(Some(10), 130));
        for row in [
            UsageMatch {
                same_route: None,
                same_legacy_route: Some(false),
                ..receipt()
            },
            UsageMatch {
                video_meter_present: true,
                ..receipt()
            },
            UsageMatch {
                zero_token_image_costs: Some(false),
                ..receipt()
            },
            UsageMatch {
                zero_token_image_costs: None,
                ..receipt()
            },
            UsageMatch {
                zero_token_image_meters: Some(false),
                ..receipt()
            },
            UsageMatch {
                zero_token_image_meters: None,
                ..receipt()
            },
            UsageMatch {
                matching: 0,
                ..receipt()
            },
            UsageMatch {
                archived_fingerprint: None,
                ..receipt()
            },
            UsageMatch {
                current_fingerprint: Some("different".into()),
                ..receipt()
            },
            UsageMatch {
                other_key_billing_receipt: true,
                ..receipt()
            },
            UsageMatch {
                non_live_usage_on_same_key: true,
                ..receipt()
            },
            UsageMatch {
                key_owner_matches: Some(false),
                ..receipt()
            },
            UsageMatch {
                same_route: None,
                ..receipt()
            },
            UsageMatch {
                usage_created_us: Some(9_999),
                ..receipt()
            },
            UsageMatch {
                usage_created_us: Some(131_000),
                ..receipt()
            },
            UsageMatch {
                // Within the full media window, but impossible at the billing instant.
                expires_ms: Some(200),
                duration_ms: Some(111),
                ..receipt()
            },
        ] {
            assert!(!row.terminal_receipt(Some(10), 130));
        }
    }
}
