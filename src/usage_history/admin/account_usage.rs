use super::{repo::source, today};
use crate::{
    Store, accounts,
    auth::scoped::{AdminCredential, ScopedPermission},
    settings::ScopedKeyPolicy,
    usage_history::{Error, Result, ok},
};
use axum::{
    Router,
    body::Bytes,
    extract::{Path, Query, State, rejection::BytesRejection},
    response::Response,
    routing::{get, post},
};
use chrono::{DateTime, Timelike, Utc};
use chrono_tz::Tz;
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;
use std::collections::HashMap;
use std::time::SystemTime;
mod gemini;

pub(super) fn routes() -> Router<(Store, Tz)> {
    Router::new()
        .route("/api/v1/admin/accounts/usage/batch", post(batch))
        .route("/api/v1/admin/accounts/{id}/usage", get(single))
}

#[derive(Deserialize)]
struct Batch {
    account_ids: Vec<Option<String>>,
    #[serde(default, rename = "force")]
    force: Option<bool>,
}
#[derive(Deserialize)]
struct Filter {
    source: Option<String>,
    force: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    platform: String,
    kind: String,
    envelope: Vec<u8>,
    in_error: bool,
    start_us: Option<i64>,
    end_us: Option<i64>,
    status: Option<String>,
}

async fn load(db: &mut SqliteConnection, ids: &[String]) -> Result<Vec<Row>> {
    Ok(sqlx::query_as("SELECT a.id,a.platform,a.account_type AS kind,d.envelope,d.status='error' AS in_error,w.start_us,w.end_us,w.status FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id LEFT JOIN current_account_session_windows w ON w.account_id=a.id WHERE a.deleted_at IS NULL AND a.id IN (SELECT value FROM json_each(?))")
        .bind(json!(ids).to_string()).fetch_all(db).await?)
}

async fn policy_on(
    db: &mut SqliteConnection,
    actor: &AdminCredential,
) -> Result<Option<ScopedKeyPolicy>> {
    match actor {
        AdminCredential::Unrestricted(claims) => {
            Store::admin_on(db, claims).await?;
            Ok(None)
        }
        AdminCredential::Key(key) => {
            let (_, policy) = key.verified_policy(db).await?;
            ScopedPermission::AccountUsageRead.authorize_policy(&policy)?;
            Ok((!policy.full_access).then_some(policy))
        }
    }
}

#[derive(sqlx::FromRow)]
struct Resource {
    id: String,
    platform: String,
    kind: String,
    parent: Option<String>,
    groups: String,
}

async fn authorize_targets(
    db: &mut SqliteConnection,
    policy: Option<&ScopedKeyPolicy>,
    ids: &[String],
    check_parent: bool,
) -> Result<()> {
    let Some(policy) = policy else {
        return Ok(());
    };
    let rows=sqlx::query_as::<_,Resource>(
        "WITH selected(id) AS (SELECT value FROM json_each(?))
         SELECT a.id,a.platform,a.account_type AS kind,a.parent_account_id AS parent,
           (SELECT json_group_array(b.group_id) FROM upstream_account_groups b WHERE b.account_id=a.id) AS groups
         FROM upstream_accounts a WHERE a.deleted_at IS NULL AND (a.id IN selected OR a.id IN
           (SELECT parent_account_id FROM upstream_accounts WHERE id IN selected AND ?))")
        .bind(json!(ids).to_string()).bind(check_parent).fetch_all(db).await?;
    let resources: HashMap<_, _> = rows.iter().map(|row| (row.id.as_str(), row)).collect();
    let allowed = |row: &Resource| -> Result<bool> {
        let groups: Vec<String> = serde_json::from_str(&row.groups).map_err(|_| Error::Storage)?;
        Ok(policy.allows_account("accounts.usage.read", &row.platform, &row.kind, &groups))
    };
    let denied = || Error::Http(404, "SCOPED_ACCOUNT_NOT_FOUND", "账户不存在");
    for id in ids {
        let row = resources.get(id.as_str()).ok_or_else(denied)?;
        if !allowed(row)? {
            return Err(denied());
        }
        if check_parent && let Some(id) = row.parent.as_deref() {
            let parent = resources.get(id).ok_or_else(denied)?;
            if parent.parent.is_some() || !allowed(parent)? {
                return Err(denied());
            }
        }
    }
    Ok(())
}

pub(crate) async fn authorize_account_usage(
    db: &mut SqliteConnection,
    actor: &AdminCredential,
    id: &str,
) -> axum::response::Result<()> {
    let policy = policy_on(db, actor).await?;
    authorize_targets(db, policy.as_ref(), &[id.to_owned()], true).await?;
    Ok(())
}

impl Row {
    fn openai_oauth(&self) -> bool {
        self.platform == "openai" && self.kind == "oauth"
    }

    fn passive(&self) -> bool {
        self.platform == "anthropic" && matches!(self.kind.as_str(), "oauth" | "setup-token")
    }
    fn unavailable(&self) -> String {
        if self.kind == "oauth"
            || matches!(self.platform.as_str(), "gemini" | "antigravity" | "grok")
        {
            return "Active account usage is unavailable".to_owned();
        }
        format!("account type {} does not support usage query", self.kind)
    }
    async fn view(
        &self,
        db: &mut SqliteConnection,
        store: &Store,
        now: DateTime<Utc>,
    ) -> Result<Option<Value>> {
        use accounts::passive_usage::Mode;
        let mode = match (self.platform.as_str(), self.kind.as_str()) {
            ("anthropic", "oauth" | "setup-token") => Mode::AnthropicPassive,
            ("gemini", _) => return gemini::read(db, store, self, now).await.map(Some),
            ("grok", _) => {
                return accounts::grok_quota::usage::read(
                    store,
                    &self.id,
                    &self.envelope,
                    self.in_error,
                    now,
                )
                .map(Some)
                .map_err(|_| Error::Storage);
            }
            ("antigravity", _) => return Ok(None),
            (_, "setup-token") => Mode::SetupEstimate,
            _ => return Ok(None),
        };
        accounts::passive_usage::local(
            &store.1,
            &self.id,
            &self.envelope,
            now,
            self.end_us,
            self.status.as_deref(),
            mode,
        )
        .map_err(|_| Error::Storage)
    }
}

fn window_start(now: DateTime<Utc>, zone: Tz, start_us: Option<i64>, end_us: Option<i64>) -> i64 {
    let local = now.with_timezone(&zone);
    start_us
        .filter(|_| end_us.is_some_and(|end| end > now.timestamp_micros()))
        .unwrap_or_else(|| {
            (now.timestamp() - i64::from(local.minute() * 60 + local.second())) * 1_000_000
        })
}

/// Standard cost in 10-decimal units. Both the page and admission use the
/// same window boundary, archive linkage and native receipt visibility.
pub(crate) async fn account_window_cost(
    db: &mut SqliteConnection,
    id: &str,
    zone: Tz,
) -> Option<i128> {
    let archive = source(db).await.ok()?;
    let window = sqlx::query_as::<_, (Option<i64>, Option<i64>)>(
        "SELECT start_us,end_us FROM current_account_session_windows WHERE account_id=?",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await
    .ok()?
    .unwrap_or_default();
    let since = window_start(SystemTime::now().into(), zone, window.0, window.1);
    let ids = json!([id]).to_string();
    let mut total = 0i128;
    for archived in super::repo::sources(archive) {
        let sql = format!(
            "SELECT m.base_cost {} WHERE m.measured_us>=?",
            today::receipts_from(archived)
        );
        let mut costs = sqlx::query_scalar::<_, String>(&sql)
            .bind(&ids)
            .bind(since)
            .fetch(&mut *db);
        while let Some(cost) = costs.next().await {
            total =
                total.checked_add(crate::usage_history::receipt_units(&cost.ok()?, archived)?)?;
        }
    }
    Some(total)
}

pub(crate) async fn attach_window_costs(db: &mut SqliteConnection, items: &mut [Value], zone: Tz) {
    let mut positions: HashMap<String, usize> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.get("window_cost_limit").is_some())
        .filter_map(|(pos, item)| Some((item["id"].as_str()?.to_owned(), pos)))
        .collect();
    if positions.is_empty() {
        return;
    }
    let Ok(archive) = source(db).await else {
        return;
    };
    let ids: Vec<_> = positions.keys().collect();
    let Ok(rows) = sqlx::query_as::<_, (String,Option<i64>,Option<i64>)>(
        "SELECT i.value,w.start_us,w.end_us FROM json_each(?) i LEFT JOIN current_account_session_windows w ON w.account_id=i.value")
        .bind(json!(ids).to_string()).fetch_all(&mut *db).await else { return; };
    let now = DateTime::<Utc>::from(SystemTime::now());
    let mut windows = std::collections::BTreeMap::<i64, Vec<String>>::new();
    for (id, start, end) in rows {
        windows
            .entry(window_start(now, zone, start, end))
            .or_default()
            .push(id);
    }
    for (since, ids) in windows {
        if let Ok(stats) = today::totals(db, &ids, since, archive).await {
            for (id, mut stat) in stats {
                if let Some(pos) = positions.remove(&id) {
                    items[pos]["current_window_cost"] = stat["standard_cost"].take();
                }
            }
        }
    }
}

pub(crate) async fn attach_grok_quota_stats(
    db: &mut SqliteConnection,
    id: &str,
    receipt: &mut Value,
    now: DateTime<Utc>,
) {
    let Some(billing) = receipt.get("billing") else {
        return;
    };
    let windows = accounts::grok_quota::usage::quota_windows(billing, now);
    let Ok(archive) = source(db).await else {
        return;
    };
    let ids = [id.to_owned()];
    for (field, start) in windows {
        if let Ok(mut stats) = today::totals(db, &ids, start, archive).await
            && let Some(stat) = stats.remove(id)
        {
            receipt[field.trim_start_matches("grok_")] = stat;
        }
    }
}

async fn attach_stats(
    db: &mut SqliteConnection,
    usage: &mut Map<String, Value>,
    now: DateTime<Utc>,
    zone: Tz,
    rows: &[Row],
) {
    let mut windows = std::collections::BTreeMap::<(&str, i64), Vec<String>>::new();
    for row in rows {
        let Some(info) = usage.get(&row.id) else {
            continue;
        };
        if row.platform == "grok" {
            let midnight =
                crate::usage_history::midnight(now.with_timezone(&zone).date_naive(), zone);
            for window in accounts::grok_quota::usage::local_windows(info, now, midnight) {
                windows.entry(window).or_default().push(row.id.clone());
            }
        } else if row.openai_oauth() {
            for (key, seconds) in [("five_hour", 18000), ("seven_day", 604800)] {
                let end = info[key]["resets_at"]
                    .as_str()
                    .and_then(|s| s.parse::<DateTime<Utc>>().ok())
                    .filter(|t| *t > now)
                    .unwrap_or(now);
                let since = end.timestamp_micros().saturating_sub(seconds * 1_000_000);
                windows
                    .entry((key, since))
                    .or_default()
                    .push(row.id.clone());
            }
        } else if row.platform != "antigravity"
            && info["five_hour"].is_object()
            && info["five_hour"].get("window_stats").is_none()
        {
            windows
                .entry((
                    "five_hour",
                    window_start(now, zone, row.start_us, row.end_us),
                ))
                .or_default()
                .push(row.id.clone());
        }
    }
    if windows.is_empty() {
        return;
    }
    let Ok(archive) = source(db).await else {
        return;
    };
    for ((key, since), ids) in windows {
        if let Ok(stats) = today::totals(db, &ids, since, archive).await {
            for (id, stat) in stats {
                if let Some(info) = usage.get_mut(&id) {
                    if key.starts_with("grok_local_usage") {
                        let progress = match key {
                            "grok_local_usage_7d" => Some("seven_day"),
                            "grok_local_usage_monthly" => Some("thirty_day"),
                            _ => None,
                        };
                        if let Some(progress) = progress
                            && info[progress].is_object()
                        {
                            info[progress]["window_stats"] = stat.clone();
                        }
                        info[key] = stat;
                        continue;
                    }
                    if info[key].is_null() {
                        info[key] = json!({"utilization":0,"utilization_unknown":true,"remaining_seconds":0,"resets_at":null});
                    }
                    info[key]["window_stats"] = stat;
                }
            }
        }
    }
}

async fn batch(
    State((store, zone)): State<(Store, Tz)>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let mut policy = policy_on(&mut tx, &actor).await?;
    let input: Batch = serde_json::from_slice(
        &body.map_err(|e| Error::Http(e.status().as_u16(), "", "Invalid request"))?,
    )
    .map_err(|_| Error::Http(400, "", "Invalid request"))?;
    let mut ids: Vec<String> = input
        .account_ids
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    authorize_targets(&mut tx, policy.as_ref(), &ids, true).await?;
    let mut errors = Map::new();
    let mut usage = Map::new();
    let now = DateTime::<Utc>::from(SystemTime::now());
    let mut rows = load(&mut tx, &ids).await?;
    // Historical rows remain available for reconciliation. Only OpenAI OAuth
    // accounts may contact an upstream, including on forced refreshes.
    let probe_ids: Vec<_> = rows
        .iter()
        .filter(|r| r.openai_oauth())
        .map(|r| r.id.clone())
        .collect();
    if !probe_ids.is_empty() {
        tx.commit().await?;
        let (probe_store, probe_actor, force) = (&store, &actor, input.force.unwrap_or_default());
        let mut probes = stream::iter(probe_ids.into_iter().map(|id| async move {
            let result = accounts::openai_usage(probe_store, probe_actor, &id, force).await;
            (id, result)
        }))
        .buffer_unordered(6);
        while let Some((id, result)) = probes.next().await {
            match result {
                Ok(info) => {
                    usage.insert(id, info);
                }
                Err(_) => {
                    errors.insert(id, "Unable to read account usage".into());
                }
            }
        }
        tx = store.0.begin().await?;
        policy = policy_on(&mut tx, &actor).await?;
        authorize_targets(&mut tx, policy.as_ref(), &ids, true).await?;
        rows = load(&mut tx, &ids).await?;
        let openai: std::collections::HashSet<_> = rows
            .iter()
            .filter(|r| r.openai_oauth())
            .map(|r| r.id.as_str())
            .collect();
        usage.retain(|id, _| openai.contains(id.as_str()));
        errors.retain(|id, _| openai.contains(id.as_str()));
    }
    for row in rows.iter().filter(|r| !r.openai_oauth()) {
        match row.view(&mut tx, &store, now).await {
            Ok(Some(info)) => {
                usage.insert(row.id.clone(), info);
            }
            Ok(None) => {
                errors.insert(row.id.clone(), row.unavailable().into());
            }
            Err(_) => {
                errors.insert(row.id.clone(), "Unable to read account usage".into());
            }
        }
    }
    let present: std::collections::HashSet<_> = rows.iter().map(|r| r.id.as_str()).collect();
    for id in ids {
        if !usage.contains_key(&id) && !errors.contains_key(&id) {
            let message = if present.contains(id.as_str()) {
                "Account changed during usage refresh"
            } else {
                "account not found"
            };
            errors.insert(id, message.into());
        }
    }
    attach_stats(&mut tx, &mut usage, now, zone, &rows).await;
    tx.commit().await?;
    Ok(ok(json!({"usage":usage,"errors":errors})))
}

async fn single(
    State((store, zone)): State<(Store, Tz)>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    Query(filter): Query<Filter>,
) -> axum::response::Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let policy = policy_on(&mut tx, &actor).await?;
    let id = accounts::account_id(&raw).map_err(|_| Error::Http(400, "", "Invalid account ID"))?;
    authorize_targets(
        &mut tx,
        policy.as_ref(),
        std::slice::from_ref(&id),
        filter.source.as_deref() != Some("passive"),
    )
    .await?;
    let row = load(&mut tx, std::slice::from_ref(&id))
        .await?
        .pop()
        .ok_or(Error::Http(404, "ACCOUNT_NOT_FOUND", "account not found"))?;
    if filter.source.as_deref() == Some("passive") && !row.passive() {
        return Err(Error::Http(
            500,
            "",
            "passive usage only supported for Anthropic OAuth/SetupToken accounts",
        )
        .into());
    }
    let now = DateTime::<Utc>::from(SystemTime::now());
    let info = if row.openai_oauth() {
        tx.commit().await.map_err(Error::from)?;
        let info =
            accounts::openai_usage(&store, &actor, &id, filter.force.as_deref() == Some("true"))
                .await?;
        tx = store.0.begin().await.map_err(Error::from)?;
        let current_policy = policy_on(&mut tx, &actor).await?;
        authorize_targets(
            &mut tx,
            current_policy.as_ref(),
            std::slice::from_ref(&id),
            true,
        )
        .await?;
        info
    } else {
        row.view(&mut tx, &store, now).await?.ok_or(Error::Http(
            501,
            "",
            "Active account usage is unavailable",
        ))?
    };
    let mut usage = Map::from_iter([(id.clone(), info)]);
    attach_stats(&mut tx, &mut usage, now, zone, std::slice::from_ref(&row)).await;
    tx.commit().await.map_err(Error::from)?;
    Ok(ok(usage.remove(&id).ok_or(Error::Storage)?))
}
