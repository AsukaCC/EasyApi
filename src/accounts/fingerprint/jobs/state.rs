use super::super::{repo, snapshot::Snapshot};
use super::wire::Protocol;
use crate::{
    Store,
    accounts::{self, Error, Result, crypto, dto::Object},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Row {
    envelope: Vec<u8>,
    credential_tag: Vec<u8>,
    available: bool,
    cooling: bool,
    fingerprint_retest_id: Option<String>,
    parent_id: Option<String>,
    parent_tag: Option<Vec<u8>>,
    platform: String,
    proxy_id: Option<String>,
    kind: String,
    end_us: Option<i64>,
    status: Option<String>,
}

pub(super) struct Account {
    row: Row,
    fields: Value,
}
impl Account {
    pub(super) async fn load(
        db: &mut SqliteConnection,
        store: &Store,
        id: &str,
        now: DateTime<Utc>,
    ) -> Result<Self> {
        let row: Row = sqlx::query_as(
            "SELECT d.envelope,d.credential_tag,a.parent_account_id AS parent_id,sc.owner_tag AS parent_tag,a.platform,a.proxy_id,a.account_type AS kind,w.end_us,w.status,
             d.fingerprint_cooldown_until_us IS NOT NULL AS cooling,d.fingerprint_retest_id,
             (d.status='active' AND d.schedulable AND
              (NOT d.auto_pause OR d.expires_at IS NULL OR d.expires_at>?2) AND
              coalesce(d.overload_until,0)<=?2 AND coalesce(d.temp_unschedulable_until,0)<=?2
              AND coalesce(d.rate_limit_reset_at,0)<=?2) AS available
             FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
             LEFT JOIN openai_shadow_credentials sc ON sc.account_id=a.id
             LEFT JOIN current_account_session_windows w ON w.account_id=a.id
             WHERE a.id=?1 AND a.deleted_at IS NULL",
        )
        .bind(id)
        .bind(now.timestamp())
        .fetch_optional(db)
        .await?
        .ok_or(Error::AccountNotFound)?;
        let fields = crypto::open_json(&store.1, id, &row.envelope)?;
        Ok(Self { row, fields })
    }
    pub(super) fn native_protocol(&self) -> Option<Protocol> {
        match (self.row.platform.as_str(), self.row.kind.as_str()) {
            ("anthropic", "oauth" | "setup-token") => Some(Protocol::ClaudeOAuth),
            ("anthropic", "bedrock") => Some(Protocol::Bedrock),
            ("anthropic", "service_account") => Some(Protocol::Vertex),
            ("openai", "oauth" | "setup-token") => Some(Protocol::Codex),
            _ => None,
        }
    }
    pub(super) fn private_fields(&self) -> Option<accounts::dto::PrivateFields> {
        serde_json::from_value(self.fields.clone()).ok()
    }
    pub(super) fn parent(&self) -> Option<&str> {
        self.row.parent_id.as_deref()
    }
    pub(super) fn parent_tag(&self) -> Option<&[u8]> {
        self.row.parent_tag.as_deref()
    }
    pub(super) fn can_sample(&self) -> bool {
        self.native_protocol().is_some()
            || matches!(self.row.platform.as_str(), "openai" | "anthropic")
                && matches!(self.row.kind.as_str(), "apikey" | "upstream")
    }
    pub(super) fn platform(&self) -> &'static str {
        if self.row.platform == "openai" {
            "openai"
        } else {
            "anthropic"
        }
    }
    pub(super) fn credential_tag(&self) -> &[u8] {
        &self.row.credential_tag
    }
    pub(super) fn proxy(&self) -> Option<&str> {
        self.row.proxy_id.as_deref()
    }
    pub(super) fn credentials(&self) -> Option<&Object> {
        self.fields["credentials"].as_object()
    }
    pub(super) fn extra(&self) -> Option<&Object> {
        self.fields.get("extra")?.as_object()
    }
    pub(super) fn current(&self) -> Value {
        self.extra()
            .and_then(|extra| extra.get("model_fingerprint"))
            .cloned()
            .unwrap_or(Value::Null)
    }
    pub(super) fn cooling(&self) -> bool {
        self.row.cooling
    }
    pub(super) fn reason(
        &self,
        store: &Store,
        id: &str,
        now: DateTime<Utc>,
    ) -> Option<&'static str> {
        if self.cooling()
            && !self
                .row
                .fingerprint_retest_id
                .as_deref()
                .is_some_and(|job| {
                    let current = self.current();
                    current["id"] == job && current["source"] == "cooldown"
                })
        {
            return Some("fingerprint_cooldown");
        }
        if self.exhausted(now) {
            return Some("quota_exhausted");
        }
        if !self.row.available
            || self.native_protocol() == Some(Protocol::Codex)
                && self.parent().is_some()
                && self.parent_tag().is_none()
            || matches!(self.row.kind.as_str(), "apikey" | "bedrock")
                && accounts::quota::eligibility(self.extra(), now).is_none()
        {
            return Some("account_unavailable");
        }
        let usage = store.2.accounts.occupancy_for(id);
        (usage.active > 0 || usage.waiting > 0).then_some("account_busy")
    }
    pub(super) fn exhausted(&self, now: DateTime<Utc>) -> bool {
        let extra = self.extra();
        let field = |key: &str| extra.and_then(|e| e.get(key));
        let codex = accounts::openai_quota::passive_windows(extra, now);
        if ["five_hour", "seven_day"]
            .iter()
            .any(|w| codex[w]["utilization"].as_f64().is_some_and(|n| n >= 100.0))
        {
            return true;
        }
        let utilization = field("session_window_utilization");
        let full = accounts::passive_usage::number(utilization) >= 1.0
            || utilization.is_none() && self.row.status.as_deref() == Some("rejected");
        if full
            && self
                .row
                .end_us
                .is_none_or(|end| end > now.timestamp_micros())
        {
            return true;
        }
        let reset = accounts::passive_usage::number(field("passive_usage_7d_reset")) as i64;
        accounts::passive_usage::number(field("passive_usage_7d_utilization")) >= 1.0
            && (reset <= 0 || now.timestamp() < reset)
    }
    pub(super) async fn observe(
        mut self,
        db: &mut SqliteConnection,
        store: &Store,
        id: &str,
        health: super::wire::Health,
    ) -> Result<Option<Vec<u8>>> {
        let now = super::now().timestamp();
        let tag = if self.platform() == "openai"
            && self.parent().is_none()
            && let Some(plan) = health.plan
        {
            let credentials = self.fields["credentials"]
                .as_object_mut()
                .ok_or(Error::Storage)?;
            accounts::openai_health::quota::save_plan(
                db,
                store,
                id,
                &self.row.kind,
                credentials,
                &plan,
            )
            .await?
        } else {
            None
        };
        if health.unauthorized {
            self.fields["error_message"] = "Model fingerprint upstream request failed".into();
        }
        let extra = self
            .fields
            .as_object_mut()
            .ok_or(Error::Storage)?
            .entry("extra")
            .or_insert_with(|| json!({}));
        if extra.is_null() {
            *extra = json!({});
        }
        extra
            .as_object_mut()
            .ok_or(Error::Storage)?
            .extend(health.windows);
        let bytes =
            zeroize::Zeroizing::new(serde_json::to_vec(&self.fields).map_err(|_| Error::Storage)?);
        let envelope = crypto::seal_bytes(&store.1, id, &bytes)?;
        let updated:String=sqlx::query_scalar("UPDATE upstream_account_data SET envelope=?1,credential_tag=coalesce(?6,credential_tag),
            status=CASE WHEN ?2 AND status='active' THEN 'error' ELSE status END,
            schedulable=CASE WHEN ?2 AND status='active' THEN 0 ELSE schedulable END,
            rate_limited_at=CASE WHEN ?3>coalesce(rate_limit_reset_at,0) THEN ?4 ELSE rate_limited_at END,
            rate_limit_reset_at=CASE WHEN ?3>coalesce(rate_limit_reset_at,0) THEN ?3 ELSE rate_limit_reset_at END,
            updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?5 RETURNING updated_at")
            .bind(envelope).bind(health.unauthorized).bind(health.reset).bind(now).bind(id).bind(&tag).fetch_one(&mut *db).await?;
        accounts::weekly::save(db, id, self.extra(), &updated).await?;
        accounts::record_change(db, id).await?;
        Ok(tag)
    }
    // The caller owns BEGIN IMMEDIATE and checked the current job in that transaction.
    // A foreign or unbound history ID must never be reassigned to this account.
    pub(super) async fn save(
        mut self,
        db: &mut SqliteConnection,
        store: &Store,
        account: &str,
        raw: &Value,
        update: bool,
    ) -> Result<()> {
        if update && self.row.platform == "openai" {
            super::cooldown::transition(
                db,
                store,
                account,
                raw,
                self.row.fingerprint_retest_id.as_deref(),
            )
            .await?;
        }
        if repo::is_test_result(raw) {
            let id = raw["id"].as_str().ok_or(Error::Storage)?;
            let started = raw["started_at"]
                .as_str()
                .and_then(|v| v.parse::<DateTime<Utc>>().ok())
                .ok_or(Error::Storage)?;
            let bytes =
                zeroize::Zeroizing::new(serde_json::to_vec(raw).map_err(|_| Error::Storage)?);
            let blob = crypto::seal_bytes(&store.1, &repo::context(id), &bytes)?;
            let changed = sqlx::query(
                "INSERT INTO model_fingerprint_runs(id,account_id,started_us,snapshot)
                VALUES(?,?,?,?) ON CONFLICT(id) DO UPDATE SET snapshot=excluded.snapshot
                WHERE ? AND model_fingerprint_runs.account_id=excluded.account_id",
            )
            .bind(id)
            .bind(account)
            .bind(started.timestamp_micros())
            .bind(blob)
            .bind(update)
            .execute(&mut *db)
            .await?;
            if changed.rows_affected() != 1 {
                return Err(super::changed());
            }
        }
        let extra = self
            .fields
            .as_object_mut()
            .ok_or(Error::Storage)?
            .entry("extra")
            .or_insert(Value::Null);
        if extra.is_null() {
            *extra = Value::Object(Object::new());
        }
        extra
            .as_object_mut()
            .ok_or(Error::Storage)?
            .insert("model_fingerprint".into(), raw.clone());
        let bytes =
            zeroize::Zeroizing::new(serde_json::to_vec(&self.fields).map_err(|_| Error::Storage)?);
        let envelope = crypto::seal_bytes(&store.1, account, &bytes)?;
        sqlx::query("UPDATE upstream_account_data SET envelope=?,fingerprint_queued_us=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?")
            .bind(envelope).bind(super::queue::queued_at(raw)).bind(account).execute(&mut *db).await?;
        accounts::record_change(db, account).await
    }
}
pub(super) fn pending(raw: &Value) -> bool {
    matches!(
        raw["status"].as_str(),
        Some("queued" | "running" | "waiting")
    )
}
pub(super) fn leased(raw: &Value, now: DateTime<Utc>) -> Result<bool> {
    if !pending(raw) {
        return Ok(false);
    }
    let Some(expires) = raw["expires_at"].as_str() else {
        return Ok(false);
    };
    Ok(expires
        .parse::<DateTime<Utc>>()
        .map_err(|_| Error::Storage)?
        > now)
}
pub(super) fn response(raw: Value, now: DateTime<Utc>) -> Result<Value> {
    Ok(json!(Snapshot::visible(raw, now)?))
}
