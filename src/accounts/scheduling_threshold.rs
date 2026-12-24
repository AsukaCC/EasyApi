//! Platform scheduling thresholds use percentages; OpenAI's independent quota auto-pause uses ratios.
use super::{Result, crypto, dto::PrivateFields, scheduling_pool::Pool, temp_rules};
use crate::{Store, settings::scheduling_thresholds};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use futures_util::TryStreamExt;
use serde_json::{Map, Value, json};
use sqlx::{Sqlite, SqliteConnection, Transaction};
use std::time::SystemTime;

pub(super) const OVERRIDE: &str = "account_scheduling_threshold";

pub(super) const ANTHROPIC_USAGE_FIELDS: &[&str] = &[
    "session_window_utilization",
    "passive_usage_7d_utilization",
    "passive_usage_7d_reset",
    "passive_usage_7d_oi_utilization",
    "passive_usage_7d_oi_reset",
    "passive_usage_sampled_at",
];

pub(super) const CODEX_USAGE_FIELDS: &[&str] = &[
    "codex_primary_used_percent",
    "codex_primary_reset_after_seconds",
    "codex_primary_window_minutes",
    "codex_secondary_used_percent",
    "codex_secondary_reset_after_seconds",
    "codex_secondary_window_minutes",
    "codex_primary_over_secondary_percent",
    "codex_usage_updated_at",
    "codex_5h_used_percent",
    "codex_5h_reset_after_seconds",
    "codex_5h_window_minutes",
    "codex_5h_reset_at",
    "codex_7d_used_percent",
    "codex_7d_reset_after_seconds",
    "codex_7d_window_minutes",
    "codex_7d_reset_at",
];

pub(super) fn editable(platform: &str) -> bool {
    platform == "openai"
}

pub(super) fn visible_override(value: &Value) -> bool {
    value.is_null() || number(value).is_some()
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|n| n.is_finite())
}

pub(super) fn reset(v: &Value) -> Option<DateTime<Utc>> {
    if let Some(s) = v.as_str() {
        return DateTime::parse_from_rfc3339(s.trim())
            .ok()
            .map(|t| t.to_utc());
    }
    DateTime::from_timestamp(v.as_f64().filter(|n| *n > 0.0)? as i64, 0)
}

fn identity<'a>(values: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| {
        values
            .get(*k)?
            .as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty())
    })
}

pub(super) fn trusted(credentials: &Map<String, Value>, extra: &Map<String, Value>) -> bool {
    let account: &[&str] = &["chatgpt_account_id"];
    let workspace: &[&str] = &[
        "workspace_id",
        "chatgpt_workspace_id",
        "organization_id",
        "org_id",
    ];
    [
        (&["email"][..], &["email", "email_address"][..]),
        (account, &["chatgpt_account_id", "account_id"][..]),
        (workspace, workspace),
    ]
    .iter()
    .all(
        |(left, right)| match (identity(credentials, left), identity(extra, right)) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => true,
        },
    )
}

pub(super) async fn openai_threshold(db: &mut SqliteConnection) -> sqlx::Result<i64> {
    Ok(scheduling_thresholds::read(db)
        .await?
        .get("openai")
        .copied()
        .unwrap_or(100))
}

/// Missing credit evidence blocks this selection only. A later probe may succeed.
pub(super) fn blocked_without_credit(
    fields: &PrivateFields,
    global: i64,
    now: DateTime<Utc>,
) -> bool {
    if global >= 100
        || fields
            .credentials
            .get(OVERRIDE)
            .and_then(number)
            .is_some_and(|v| (1..=100).contains(&(v.round() as i64)))
    {
        return false;
    }
    decision("openai", "oauth", fields, global, now).is_some()
        && fields
            .extra
            .as_ref()
            .and_then(|e| super::openai_quota_pause::credit(e, now))
            != Some(true)
}

struct Pause {
    window: &'static str,
    used: f64,
    threshold: i64,
    until: DateTime<Utc>,
}

fn decision(
    platform: &str,
    kind: &str,
    fields: &PrivateFields,
    global: i64,
    now: DateTime<Utc>,
) -> Option<Pause> {
    if !editable(platform) {
        return None;
    }
    let extra = fields.extra.as_ref()?;
    let threshold = fields
        .credentials
        .get(OVERRIDE)
        .and_then(number)
        .map(|value| value.round() as i64)
        .filter(|n| (1..=100).contains(n))
        .unwrap_or(global);
    if threshold >= 100 {
        return None;
    }
    let mut winner: Option<Pause> = None;
    let mut consider = |window, used: Option<f64>, until: Option<DateTime<Utc>>| {
        let Some((used, until)) = used.zip(until) else {
            return;
        };
        if used < threshold as f64 || until <= now {
            return;
        }
        if winner
            .as_ref()
            .is_none_or(|p| until > p.until || (until == p.until && used > p.used))
        {
            winner = Some(Pause {
                window,
                used,
                threshold,
                until,
            });
        }
    };
    let observed = extra
        .get("codex_usage_updated_at")
        .and_then(Value::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.to_utc());
    if observed.is_some_and(|at| now - at >= Duration::hours(2))
        || (kind == "oauth" && !trusted(&fields.credentials, extra))
    {
        return None;
    }
    for window in ["5h", "7d"] {
        let used = extra
            .get(&format!("codex_{window}_used_percent"))
            .and_then(number);
        let absolute = extra.get(&format!("codex_{window}_reset_at"));
        // Go's window-reset check only recognizes RFC3339 for its absolute field;
        // numeric reset times still use the relative clock for that initial check.
        if absolute.is_some_and(|v| !v.is_string())
            && let Some(at) = observed
            && let Some(seconds) = extra
                .get(&format!("codex_{window}_reset_after_seconds"))
                .and_then(|v| {
                    v.as_str().map_or_else(
                        || v.as_f64().map(|n| n as i64),
                        |s| s.trim().parse::<i64>().ok(),
                    )
                })
            && seconds > 0
            && (now - at).num_seconds() >= seconds
        {
            continue;
        }
        consider(window, used, absolute.and_then(reset));
    }
    winner
}

struct Pending {
    id: String,
    tag: Vec<u8>,
    pause: Pause,
}

// The read pass can stop at the first change. A write pass rechecks the group, snapshots and
// settings under one lock before applying any decision or publishing scheduler events.
async fn pending(
    db: &mut SqliteConnection,
    store: &Store,
    pool: &Pool,
    platform: &str,
    now: DateTime<Utc>,
    first_only: bool,
    mut probes: Option<&mut CreditBatch>,
) -> Result<Vec<Pending>> {
    if !editable(platform) {
        return Ok(Vec::new());
    }
    let global = openai_threshold(db).await?;
    let defaults = if probes.is_some() {
        crate::settings::ops::quota_defaults(db).await?
    } else {
        Default::default()
    };
    let mut rows = sqlx::query_as::<_, (String, String, Vec<u8>, Vec<u8>, bool)>(
        "WITH members(id) AS (
            SELECT DISTINCT account_id FROM upstream_account_groups WHERE NOT ?3 AND group_id IN (SELECT value FROM json_each(?1))
            UNION ALL
            SELECT a.id FROM managed_upstream_accounts a WHERE a.platform=?2 AND (?3 OR
                (?1 IS NULL AND NOT EXISTS (SELECT 1 FROM upstream_account_groups g WHERE g.account_id=a.id)))
         )
         SELECT a.id,a.account_type,d.envelope,d.credential_tag,
                a.parent_account_id IS NULL
         FROM members m JOIN managed_upstream_accounts a ON a.id=m.id JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.platform=?2 AND a.deleted_at IS NULL AND d.status='active' AND d.schedulable AND d.fingerprint_cooldown_until_us IS NULL
           AND (d.auto_pause=0 OR d.expires_at IS NULL OR d.expires_at>unixepoch())
           AND coalesce(d.rate_limit_reset_at,0)<=unixepoch() AND coalesce(d.overload_until,0)<=unixepoch()
           AND coalesce(d.temp_unschedulable_until,0)<=unixepoch()"
    ).bind(pool.group_ids_json.as_deref()).bind(platform).bind(pool.platform_wide).fetch(db);
    let mut changes = Vec::new();
    while let Some((id, kind, envelope, tag, parent)) = rows.try_next().await? {
        let fields = crypto::open(&store.1, &id, &envelope)?;
        if kind == "apikey" && super::quota::eligibility(fields.extra.as_ref(), now).is_none() {
            continue;
        }
        let pause = decision(platform, &kind, &fields, global, now);
        if kind == "oauth"
            && parent
            && let Some(extra) = fields.extra.as_ref()
            && trusted(&fields.credentials, extra)
        {
            use super::openai_quota_pause::{self as quota, Gate};
            let explicit = fields
                .credentials
                .get(OVERRIDE)
                .and_then(number)
                .is_some_and(|n| (1.0..=100.0).contains(&n));
            let inherited = pause.is_some() && !explicit;
            let credit = quota::credit(extra, now);
            if let Some(batch) = probes.as_deref_mut() {
                if credit.is_none() && !(explicit && pause.is_some()) {
                    let gate = quota::decision(extra, defaults, now, true);
                    if (gate == Gate::NeedCredit || (inherited && gate != Gate::Pause))
                        && let Some(probe) = store.2.credit_probes.claim(id, tag)
                    {
                        batch.accounts.push(probe);
                        if batch.accounts.len() >= batch.limit {
                            break;
                        }
                    }
                }
                continue;
            }
            // Do not persist a global pause on a failed or missing balance observation.
            if inherited && credit != Some(false) {
                continue;
            }
        }
        if probes.is_some() {
            continue;
        }
        if let Some(pause) = pause {
            changes.push(Pending { id, tag, pause });
            if first_only {
                break;
            }
        }
    }
    Ok(changes)
}

/// One aggregate deadline and at most four upstream probes across admission retries and groups.
#[derive(Default)]
pub(crate) struct CreditPass {
    deadline: Option<tokio::time::Instant>,
    count: usize,
}
// Followers wait for the leader to commit. Each admission then re-reads the current
// account inside its own transaction, so no cached authorization decision is shared.
#[derive(Default)]
pub(crate) struct CreditProbes(std::sync::Mutex<std::collections::HashMap<String, Flight>>);
struct Flight {
    tag: Vec<u8>,
    until: tokio::time::Instant,
    done: tokio::sync::watch::Receiver<()>,
}
struct Probe {
    leader: Option<(String, Vec<u8>, tokio::sync::watch::Sender<()>)>,
    done: tokio::sync::watch::Receiver<()>,
}
impl CreditProbes {
    fn claim(&self, id: String, tag: Vec<u8>) -> Option<Probe> {
        let now = tokio::time::Instant::now();
        let mut flights = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(flight) = flights.get(&id).filter(|f| f.tag == tag && f.until > now) {
            return flight.done.has_changed().is_ok().then(|| Probe {
                leader: None,
                done: flight.done.clone(),
            });
        }
        if flights.len() >= 4096 {
            flights.retain(|_, f| f.until > now);
            if flights.len() >= 4096 && !flights.contains_key(&id) {
                return None;
            }
        }
        let (sender, done) = tokio::sync::watch::channel(());
        flights.insert(
            id.clone(),
            Flight {
                tag: tag.clone(),
                until: now + std::time::Duration::from_secs(30),
                done: done.clone(),
            },
        );
        Some(Probe {
            leader: Some((id, tag, sender)),
            done,
        })
    }
}
pub(crate) struct CreditBatch {
    accounts: Vec<Probe>,
    limit: usize,
    deadline: tokio::time::Instant,
}
impl CreditPass {
    pub(crate) async fn prepare(
        &mut self,
        db: &mut SqliteConnection,
        store: &Store,
        pool: &Pool,
        now: DateTime<Utc>,
    ) -> Result<Option<CreditBatch>> {
        let start = tokio::time::Instant::now();
        if self.count >= 4 || self.deadline.is_some_and(|v| v <= start) {
            return Ok(None);
        }
        let mut batch = CreditBatch {
            accounts: Vec::new(),
            limit: 4 - self.count,
            deadline: start,
        };
        pending(db, store, pool, "openai", now, false, Some(&mut batch)).await?;
        if batch.accounts.is_empty() {
            return Ok(None);
        }
        batch.deadline = *self
            .deadline
            .get_or_insert_with(|| tokio::time::Instant::now() + std::time::Duration::from_secs(3));
        self.count += batch.accounts.len();
        Ok(Some(batch))
    }
}
impl CreditBatch {
    pub(crate) async fn refresh(self, store: &Store) {
        let mut pending = Vec::new();
        for mut probe in self.accounts {
            if let Some((id, tag, done)) = probe.leader.take() {
                let store = store.clone();
                tokio::spawn(async move {
                    let _ = tokio::time::timeout(
                        std::time::Duration::from_secs(3),
                        super::openai_quota::probe_credits(&store, &id, &tag),
                    )
                    .await;
                    drop(done);
                });
            }
            pending.push(async move {
                let _ = probe.done.changed().await;
            });
        }
        let _ =
            tokio::time::timeout_at(self.deadline, futures_util::future::join_all(pending)).await;
    }
}

pub(crate) async fn openai_selection(
    store: &Store,
    group: &str,
) -> Result<Transaction<'static, Sqlite>> {
    let pool = Pool::group(Some(group));
    let mut tx = store.0.begin().await?;
    if let Some(batch) = CreditPass::default()
        .prepare(&mut tx, store, &pool, SystemTime::now().into())
        .await?
    {
        tx.rollback().await?;
        batch.refresh(store).await;
        tx = store.0.begin().await?;
    }
    if !changes_due(&mut tx, store, &pool, "openai", SystemTime::now().into()).await? {
        return Ok(tx);
    }
    tx.rollback().await?;
    write(store, &pool, "openai").await
}

pub(crate) async fn changes_due(
    db: &mut SqliteConnection,
    store: &Store,
    pool: &Pool,
    platform: &str,
    now: DateTime<Utc>,
) -> Result<bool> {
    Ok(!pending(db, store, pool, platform, now, true, None)
        .await?
        .is_empty())
}

pub(crate) async fn write(
    store: &Store,
    pool: &Pool,
    platform: &str,
) -> Result<Transaction<'static, Sqlite>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    apply_to_pool(&mut tx, store, pool, platform, SystemTime::now().into()).await?;
    Ok(tx)
}

pub(crate) async fn apply_to_pool(
    db: &mut SqliteConnection,
    store: &Store,
    pool: &Pool,
    platform: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    for change in pending(db, store, pool, platform, now, false, None).await? {
        let p = change.pause;
        let until = p.until.timestamp();
        let message = format!(
            "{platform} scheduling threshold reached for {}: {:.1}% used >= {}%; paused until {}",
            p.window,
            p.used,
            p.threshold,
            p.until.to_rfc3339_opts(SecondsFormat::Secs, true)
        );
        let reason = json!({"source":"account_scheduling_threshold","platform":platform,"window":p.window,"threshold_percent":p.threshold,
            "used_percent":p.used,"until_unix":until,"triggered_at_unix":now.timestamp(),"error_message":message});
        temp_rules::apply_on(
            db,
            store,
            &change.id,
            &change.tag,
            temp_rules::Change::Account {
                until: until + i64::from(p.until.timestamp_subsec_nanos() > 0),
                reason: reason.to_string(),
            },
            now.timestamp(),
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archived_accounts_cannot_edit_or_trigger_pauses() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let fields: PrivateFields =
            serde_json::from_value(json!({"credentials":{"account_scheduling_threshold":70},
            "extra":{"codex_5h_used_percent":90,"codex_5h_reset_at":now+Duration::hours(1)}}))
            .unwrap();
        for platform in [
            "opencode_go",
            "grok",
            "anthropic",
            "kimi",
            "minimax",
            "zhipu",
            "composite",
            "unknown",
        ] {
            assert!(!editable(platform));
            assert!(decision(platform, "apikey", &fields, 85, now).is_none());
        }
        assert!(editable("openai"));
        assert!(decision("openai", "apikey", &fields, 100, now).is_some());
    }

    #[test]
    fn retired_usage_fields_do_not_pause_openai() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let later = now + Duration::hours(1);
        let fields: PrivateFields = serde_json::from_value(json!({"credentials":{},
            "extra":{"grok_sched_utilization":92,"grok_sched_reset_at":later,
                "passive_usage_7d_utilization":1,"passive_usage_7d_reset":later,
                "opencode_go_weekly_used_percent":95,"opencode_go_weekly_reset_at":later}}))
        .unwrap();
        assert!(decision("openai", "oauth", &fields, 80, now).is_none());
    }

    #[test]
    fn codex_uses_latest_qualifying_window_until_reset() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let later = now + Duration::days(2);
        let fields: PrivateFields = serde_json::from_value(json!({"credentials":{},
            "extra":{"codex_5h_used_percent":95,"codex_5h_reset_at":now+Duration::hours(1),
                     "codex_7d_used_percent":"85","codex_7d_reset_at":later}}))
        .unwrap();
        let pause = decision("openai", "oauth", &fields, 85, now).unwrap();
        assert_eq!((pause.window, pause.until), ("7d", later));
        assert_eq!(
            decision("openai", "oauth", &fields, 86, now)
                .unwrap()
                .window,
            "5h"
        );
        assert!(decision("openai", "oauth", &fields, 85, later).is_none());
    }

    #[test]
    fn account_override_rounding_snapshot_age_and_oauth_identity_match_upstream() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let extra = json!({"codex_5h_used_percent":76,"codex_5h_reset_at":now+Duration::hours(1),
            "codex_7d_used_percent":"77.5","codex_7d_reset_at":now+Duration::hours(1),
            "email_address":"fixture@example.test"});
        let mut fields = PrivateFields {
            credentials:
                json!({"account_scheduling_threshold":"75.5","email":"Fixture@example.test"})
                    .as_object()
                    .unwrap()
                    .clone(),
            extra: extra.as_object().cloned(),
            error_message: String::new(),
            temp_unschedulable_reason: String::new(),
            notes: None,
        };
        assert!(!blocked_without_credit(&fields, 75, now));
        let mut inherited: PrivateFields =
            serde_json::from_value(serde_json::to_value(&fields).unwrap()).unwrap();
        inherited.credentials.remove(OVERRIDE);
        assert!(blocked_without_credit(&inherited, 75, now));
        assert!(!blocked_without_credit(&inherited, 100, now));
        inherited.extra.as_mut().unwrap().insert(
            "codex_credits_snapshot".into(),
            json!({"fetched_at":now.timestamp(),"credits":{"balance":"0.001"}}),
        );
        assert!(!blocked_without_credit(&inherited, 75, now));
        let pause = decision("openai", "oauth", &fields, 100, now).unwrap();
        assert_eq!((pause.threshold, pause.window), (76, "7d"));
        fields
            .credentials
            .insert("email".into(), json!("other@example.test"));
        assert!(decision("openai", "oauth", &fields, 100, now).is_none());
        assert!(decision("openai", "apikey", &fields, 100, now).is_some());
        fields.extra.as_mut().unwrap().insert(
            "codex_usage_updated_at".into(),
            json!(now - Duration::hours(2)),
        );
        assert!(decision("openai", "apikey", &fields, 100, now).is_none());
        fields
            .extra
            .as_mut()
            .unwrap()
            .remove("codex_usage_updated_at");
        fields.credentials.insert(OVERRIDE.into(), json!(100));
        assert!(decision("openai", "apikey", &fields, 1, now).is_none());
        fields.credentials.insert(OVERRIDE.into(), json!(-1));
        assert!(decision("openai", "apikey", &fields, 76, now).is_some());
    }
}

#[tokio::test(start_paused = true)]
async fn credit_probes_share_completion_and_respect_credential_changes() {
    let probes = CreditProbes::default();
    let claim = |tag| probes.claim("fixture".into(), vec![tag]);
    let first = claim(1).unwrap();
    let mut second = claim(1).unwrap();
    assert!(first.leader.is_some() && second.leader.is_none());
    assert!(second.done.has_changed().is_ok());
    drop(first);
    assert!(second.done.changed().await.is_err());
    assert!(claim(1).is_none());
    assert!(claim(2).unwrap().leader.is_some());
    assert!(claim(2).is_none());
    tokio::time::advance(std::time::Duration::from_secs(30)).await;
    assert!(claim(2).unwrap().leader.is_some());
}
