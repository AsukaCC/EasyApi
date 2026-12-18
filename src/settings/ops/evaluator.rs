//! Evaluate persisted rules on the service worker; SMTP runs after the event commits.
mod dispatch;
mod mail;
use super::{Section, Store, monitoring, parse, read_raw, runtime::Runtime};
use super::{
    jobs::{heartbeat, now_us},
    system_metrics::Global,
};
use crate::accounts::ops_stats;
use serde_json::Value;
use sqlx::SqliteConnection;
use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Rule {
    id: String,
    name: String,
    enabled: bool,
    severity: String,
    metric_type: String,
    operator: String,
    threshold: f64,
    window_minutes: i64,
    sustained_minutes: i64,
    cooldown_minutes: i64,
    notify_email: bool,
    filters: Option<String>,
    updated_us: i64,
}
#[derive(Default)]
struct Scope {
    platform: String,
    group: Option<String>,
    region: Option<String>,
}
impl Rule {
    fn scope(&self) -> Scope {
        let raw = parse(self.filters.as_deref()).unwrap_or(Value::Null);
        let text = |key: &str| {
            raw[key]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        Scope {
            platform: text("platform").unwrap_or_default(),
            group: text("group_id"),
            region: text("region"),
        }
    }
    fn breached(&self, v: f64) -> bool {
        match self.operator.trim() {
            ">" => v > self.threshold,
            ">=" => v >= self.threshold,
            "<" => v < self.threshold,
            "<=" => v <= self.threshold,
            "==" => v == self.threshold,
            "!=" => v != self.threshold,
            _ => false,
        }
    }
    fn required(&self, interval: i64) -> i64 {
        let seconds = self.sustained_minutes.max(1).saturating_mul(60);
        seconds / interval + i64::from(seconds % interval != 0)
    }
}

#[derive(Default)]
struct Streak {
    last: i64,
    breaches: i64,
}
impl Streak {
    fn sample(&mut self, now: i64, interval: i64, breached: bool) -> i64 {
        if !breached || now.saturating_sub(self.last) > 2 * interval * 1_000_000 {
            self.breaches = 0
        }
        self.last = now;
        if breached {
            self.breaches = self.breaches.saturating_add(1)
        }
        self.breaches
    }
}
async fn metric(
    db: &mut SqliteConnection,
    rule: &Rule,
    scope: &Scope,
    system: &Global,
    now: i64,
) -> Result<Option<f64>, sqlx::Error> {
    let kind = rule.metric_type.trim();
    match kind {
        "success_rate" | "error_rate" | "upstream_error_rate" => Ok(super::requests::Counts::read(
            db,
            now,
            rule.window_minutes,
            &scope.platform,
            scope.group.as_deref(),
        )
        .await?
        .and_then(|counts| counts.percentage(kind))),
        "cpu_usage_percent" => Ok(system.cpu_usage_percent),
        "memory_usage_percent" => Ok(system.memory_usage_percent),
        "concurrency_queue_depth" => Ok(system.concurrency_queue_depth.map(|n| n as f64)),
        "group_available_accounts" | "group_available_ratio" | "group_rate_limit_ratio"
            if scope.group.is_none() =>
        {
            Ok(None)
        }
        "group_available_accounts"
        | "group_available_ratio"
        | "group_rate_limit_ratio"
        | "account_rate_limited_count"
        | "account_error_count"
        | "account_error_ratio"
        | "account_temp_unscheduled_count"
        | "overload_account_count" => {
            let counts =
                ops_stats::counts(db, &scope.platform, scope.group.as_deref(), now / 1_000_000)
                    .await?;
            Ok(counts.metric(kind, scope.group.as_deref()))
        }
        "proxy_expired_count" => {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM current_upstream_proxies WHERE status='expired'",
            )
            .fetch_one(db)
            .await?;
            Ok(Some(count as f64))
        }
        "proxy_expiring_soon_count" => {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM current_upstream_proxies WHERE status='active'
                AND expires_at>?1 AND expires_at<=?1+86400*expiry_warn_days",
            )
            .bind(now / 1_000_000)
            .fetch_one(db)
            .await?;
            Ok(Some(count as f64))
        }
        _ => Ok(None),
    }
}
struct Evaluator {
    owner: String,
    states: HashMap<String, Streak>,
    mail_attempts: VecDeque<i64>,
}
#[derive(Default)]
struct Summary {
    rules: usize,
    enabled: usize,
    evaluated: usize,
    created: usize,
    resolved: usize,
    emailed: usize,
}
impl Summary {
    fn message(&self) -> String {
        format!(
            "rules={} enabled={} evaluated={} created={} resolved={} emails_sent={}",
            self.rules, self.enabled, self.evaluated, self.created, self.resolved, self.emailed
        )
    }
}
impl Store {
    pub async fn run_ops_alerts(&self) {
        if self.8.ops.enabled == Some(false) {
            return;
        }
        let mut worker = Evaluator {
            owner: Uuid::now_v7().to_string(),
            states: HashMap::new(),
            mail_attempts: VecDeque::new(),
        };
        loop {
            let raw =
                sqlx::query_scalar::<_, String>("SELECT value FROM ops_settings WHERE name=?")
                    .bind(Section::Alert.key())
                    .fetch_optional(&self.0)
                    .await;
            let Ok(raw) = raw else {
                tokio::time::sleep(Duration::from_secs(60)).await;
                continue;
            };
            let cfg = Runtime::stored(parse(raw.as_deref()));
            let interval = cfg.interval();
            if let Err(_err) = worker.tick(self, &cfg, interval).await {
                self.log_warning("ops.alerts", "Ops alert evaluation deferred");
            }
            tokio::time::sleep(Duration::from_secs(interval as u64)).await;
        }
    }
}
impl Evaluator {
    async fn tick(
        &mut self,
        store: &Store,
        cfg: &Runtime,
        interval: i64,
    ) -> Result<(), sqlx::Error> {
        if !monitoring(&mut *store.0.acquire().await?).await? {
            return Ok(());
        }
        let now = now_us();
        let lock = cfg.leader();
        if let Some((key, ttl)) = lock {
            let acquired=sqlx::query("INSERT INTO ops_evaluator_leases(name,owner,expires_us) VALUES(?1,?2,?3)
                ON CONFLICT(name) DO UPDATE SET owner=excluded.owner,expires_us=excluded.expires_us WHERE expires_us<=?4")
                .bind(key).bind(&self.owner).bind(now.saturating_add(ttl.saturating_mul(1_000_000))).bind(now).execute(&store.0).await?;
            if acquired.rows_affected() == 0 {
                return Ok(());
            }
        }
        let result = tokio::time::timeout(
            Duration::from_secs(45),
            self.evaluate(store, cfg, interval, now),
        )
        .await;
        let ended = now_us();
        if let Some((key, _)) = lock {
            sqlx::query("DELETE FROM ops_evaluator_leases WHERE name=? AND owner=?")
                .bind(key)
                .bind(&self.owner)
                .execute(&store.0)
                .await?;
        }
        let success = matches!(result, Ok(Ok(_)));
        let summary = result.ok().and_then(Result::ok).map(|r| r.message());
        heartbeat(
            store,
            "ops_alert_evaluator",
            now,
            ended,
            (!success).then_some("alert evaluation incomplete"),
            summary,
        )
        .await?;
        Ok(())
    }
    async fn evaluate(
        &mut self,
        store: &Store,
        cfg: &Runtime,
        interval: i64,
        now: i64,
    ) -> Result<Summary, sqlx::Error> {
        let rules: Vec<Rule> = sqlx::query_as("SELECT * FROM ops_alert_rules ORDER BY id DESC")
            .fetch_all(&store.0)
            .await?;
        let ids: std::collections::HashSet<_> = rules.iter().map(|r| r.id.as_str()).collect();
        self.states.retain(|id, _| ids.contains(id.as_str()));
        let mut summary = Summary {
            rules: rules.len(),
            ..Default::default()
        };
        let system = Global::latest(store)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        for rule in rules.iter().filter(|r| r.enabled) {
            summary.enabled += 1;
            let scope = rule.scope();
            let sample = metric(&mut *store.0.acquire().await?, rule, &scope, &system, now).await;
            let state = self.states.entry(rule.id.clone()).or_default();
            let Ok(Some(value)) = sample else {
                state.sample(now, interval, false);
                continue;
            };
            summary.evaluated += 1;
            let breached = rule.breached(value);
            let firing =
                state.sample(now, interval, breached) >= rule.required(interval) && breached;
            match dispatch::apply(
                store,
                rule,
                &scope,
                now,
                value,
                firing,
                cfg.leader().map(|(key, _)| (key, self.owner.as_str())),
            )
            .await?
            {
                dispatch::Change::Fired(id, description) => {
                    summary.created += 1;
                    if mail::notify(
                        store,
                        cfg,
                        rule,
                        &id,
                        &description,
                        value,
                        now,
                        &mut self.mail_attempts,
                    )
                    .await
                    {
                        summary.emailed += 1
                    }
                }
                dispatch::Change::Resolved => summary.resolved += 1,
                dispatch::Change::None => (),
            }
        }
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::Streak;
    #[test]
    fn consecutive_samples_reset_on_a_missed_window_or_missing_metric() {
        let mut state = Streak::default();
        assert_eq!(state.sample(60_000_000, 60, true), 1);
        assert_eq!(state.sample(180_000_000, 60, true), 2);
        assert_eq!(state.sample(300_000_001, 60, true), 1);
        assert_eq!(state.sample(360_000_001, 60, false), 0);
        assert_eq!(state.sample(420_000_001, 60, true), 1);
    }
}
