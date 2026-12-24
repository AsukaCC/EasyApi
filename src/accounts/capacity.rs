use super::{dispatch::sessions, dto::Object};
use crate::{Store, groups::Error};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
};
use futures_util::TryStreamExt;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::HashMap;

const EDIT_FIELDS: &[&str] = &[
    "window_cost_limit",
    "window_cost_sticky_reserve",
    "max_sessions",
    "session_idle_timeout_minutes",
    "base_rpm",
    "rpm_strategy",
    "rpm_sticky_buffer",
    "user_msg_queue_mode",
    "user_msg_queue_enabled",
];
const OAUTH_EDIT_FIELDS: &[&str] = &[
    "cache_ttl_override_enabled",
    "cache_ttl_override_target",
    "custom_base_url_enabled",
    "custom_base_url",
];

pub(super) fn sanitize_rpm(extra: &mut Object) {
    if let Some(rpm) = extra.get_mut("base_rpm") {
        *rpm = limit(Some(rpm)).min(10000).into();
    }
}

pub(super) fn edit(saved: &mut Object, incoming: &mut Object) {
    sanitize_rpm(incoming);
    for &key in EDIT_FIELDS.iter().chain(OAUTH_EDIT_FIELDS) {
        if let Some(value) = incoming.remove(key) {
            saved.insert(key.into(), value);
        } else {
            saved.remove(key);
        }
    }
}

pub(super) fn take_bulk(incoming: &mut Object, changes: &mut Object) {
    sanitize_rpm(incoming);
    for &key in EDIT_FIELDS {
        if let Some(value) = incoming.remove(key) {
            changes.insert(key.into(), value);
        }
    }
}

pub(super) fn queue_mode(
    extra: Option<&Object>,
) -> Option<crate::gemini_config::user_message_queue::Mode> {
    use crate::gemini_config::user_message_queue::Mode;
    let extra = extra?;
    match extra.get("user_msg_queue_mode").and_then(Value::as_str) {
        None | Some("") => (extra.get("user_msg_queue_enabled") == Some(&Value::Bool(true)))
            .then_some(Mode::Serialize),
        Some(value) => Mode::parse(value),
    }
}

pub(super) fn rpm_buffer(extra: Option<&Object>, concurrency: i64, rpm: i64) -> i64 {
    let integer = |key: &str| limit(extra.and_then(|m| m.get(key)));
    let buffer = integer("rpm_sticky_buffer");
    if buffer > 0 {
        buffer
    } else {
        concurrency
            .max(0)
            .saturating_add(integer("max_sessions"))
            .max(rpm / 5)
            .max(1)
    }
}

#[derive(Default, Serialize)]
struct Capacity {
    group_id: String,
    concurrency_used: i64,
    concurrency_max: i64,
    sessions_used: i64,
    sessions_max: i64,
    rpm_used: i64,
    rpm_max: i64,
}

pub(super) fn limit(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| {
                n.as_f64()
                    .filter(|v| *v < i64::MAX as f64)
                    .map(|v| v as i64)
            })
            .unwrap_or(0),
        _ => 0,
    }
    .max(0)
}

async fn summarize(store: &Store, db: &mut SqliteConnection) -> Result<Vec<Capacity>, Error> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM managed_groups WHERE status='active' AND deleted_at IS NULL ORDER BY sort_order,id",
    )
    .fetch_all(&mut *db)
    .await?;
    let mut result: Vec<_> = ids
        .iter()
        .map(|id| Capacity {
            group_id: id.clone(),
            ..Default::default()
        })
        .collect();
    let positions: HashMap<_, _> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let loads = store.2.account_occupancy(db).await?;
    let mut membership = HashMap::new();
    let mut idle = HashMap::new();
    // A shared account needs one decryption, regardless of how many groups refer to it.
    let mut rows=sqlx::query_as::<_,(String,Option<i64>,Option<Vec<u8>>,String,i64)>(
        "SELECT a.id,d.concurrency,d.envelope,json_group_array(g.id),coalesce(r.requests,0)
         FROM managed_groups g JOIN upstream_account_groups b ON b.group_id=g.id
         JOIN managed_upstream_accounts a ON a.id=b.account_id
         LEFT JOIN upstream_account_data d ON d.account_id=a.id
         LEFT JOIN anthropic_account_rpm r ON r.account_id=a.id AND r.minute=unixepoch()/60
         WHERE g.deleted_at IS NULL AND g.status='active' AND a.deleted_at IS NULL AND
         (d.account_id IS NULL OR (d.status='active' AND d.schedulable AND d.fingerprint_cooldown_until_us IS NULL AND
          (d.expires_at IS NULL OR d.expires_at>unixepoch() OR NOT d.auto_pause) AND
          coalesce(d.temp_unschedulable_until,0)<=unixepoch() AND
          coalesce(d.rate_limit_reset_at,0)<=unixepoch() AND coalesce(d.overload_until,0)<=unixepoch()))
         GROUP BY a.id").fetch(&mut *db);
    while let Some((id, concurrency, envelope, groups, current_rpm)) = rows.try_next().await? {
        let concurrency = concurrency.ok_or(Error::Data)?;
        let private = super::crypto::open(&store.1, &id, &envelope.ok_or(Error::Data)?)
            .map_err(|_| Error::Data)?;
        let extra = private.extra.unwrap_or_default();
        let sessions = limit(extra.get("max_sessions"));
        let rpm = limit(extra.get("base_rpm"));
        let indices = serde_json::from_str::<Vec<String>>(&groups)?
            .into_iter()
            .map(|g| positions.get(g.as_str()).copied().ok_or(Error::Data))
            .collect::<Result<Vec<_>, _>>()?;
        let minutes = if sessions > 0 {
            limit(extra.get("session_idle_timeout_minutes"))
        } else {
            0
        };
        idle.insert(id.clone(), sessions::idle_seconds(minutes));
        for &index in &indices {
            let cap = &mut result[index];
            cap.concurrency_used += i64::from(loads.get(&id).map_or(0, |load| load.active));
            cap.concurrency_max = cap
                .concurrency_max
                .checked_add(concurrency)
                .ok_or(Error::Data)?;
            cap.sessions_max = cap.sessions_max.checked_add(sessions).ok_or(Error::Data)?;
            cap.rpm_used = cap.rpm_used.checked_add(current_rpm).ok_or(Error::Data)?;
            cap.rpm_max = cap.rpm_max.checked_add(rpm).ok_or(Error::Data)?;
        }
        membership.insert(id, indices);
    }
    drop(rows);
    if result.iter().any(|cap| cap.sessions_max > 0) {
        idle.retain(|id, _| membership[id].iter().any(|&i| result[i].sessions_max > 0));
        for (id, used) in sessions::counts(db, &idle).await? {
            for &index in &membership[&id] {
                let cap = &mut result[index];
                if cap.sessions_max > 0 {
                    cap.sessions_used = cap.sessions_used.checked_add(used).ok_or(Error::Data)?;
                }
            }
        }
    }
    for cap in &mut result {
        if cap.rpm_max == 0 {
            cap.rpm_used = 0;
        }
    }
    Ok(result)
}

pub(crate) async fn read(
    State(store): State<Store>,
    headers: HeaderMap,
) -> axum::response::Result<Response> {
    let claims = store.admin_claims(&headers)?;
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    Store::admin_on(&mut tx, &claims).await?;
    let capacity = summarize(&store, &mut tx).await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"code":500,"message":"Failed to get group capacity summary"})),
        )
    })?;
    tx.commit().await.map_err(Error::from)?;
    Ok(crate::groups::success(json!(capacity)))
}
