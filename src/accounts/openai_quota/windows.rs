use super::*;
use chrono::{DateTime, Utc};
use std::{collections::HashMap, sync::Mutex, time::Instant};

#[derive(Default)]
pub(crate) struct UsageProbeTimes(Mutex<HashMap<String, Instant>>);
impl UsageProbeTimes {
    pub(in crate::accounts) fn begin(&self, id: &str, force: bool, ttl: Duration) -> bool {
        let now = Instant::now();
        let mut entries = self.0.lock().expect("account usage probe cache");
        if !force && entries.get(id).is_some_and(|t| *t > now) {
            return false;
        }
        if entries.len() >= 4096 {
            entries.retain(|_, t| *t > now);
            if entries.len() >= 4096
                && !entries.contains_key(id)
                && let Some(oldest) = entries
                    .iter()
                    .min_by_key(|(_, t)| **t)
                    .map(|(k, _)| k.clone())
            {
                entries.remove(&oldest);
            }
        }
        entries.insert(id.into(), now + ttl);
        true
    }
}

fn timestamp(extra: &Object, key: &str) -> Option<DateTime<Utc>> {
    extra.get(key)?.as_str()?.parse().ok()
}

pub(in crate::accounts) fn view(extra: Option<&Object>, now: DateTime<Utc>) -> Value {
    let mut result = json!({"source":"passive"});
    let Some(extra) = extra else { return result };
    let observed = timestamp(extra, "codex_usage_updated_at");
    if let Some(at) = observed {
        result["updated_at"] = json!(at);
    }
    for (name, key) in [("5h", "five_hour"), ("7d", "seven_day")] {
        let Some(value) = extra.get(&format!("codex_{name}_used_percent")) else {
            continue;
        };
        let Some(percent) = value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse().ok())
            .filter(|v| v.is_finite())
        else {
            continue;
        };
        let reset = timestamp(extra, &format!("codex_{name}_reset_at")).or_else(|| {
            let value = extra.get(&format!("codex_{name}_reset_after_seconds"))?;
            let secs = value
                .as_i64()
                .or_else(|| value.as_str()?.trim().parse().ok())
                .filter(|n| *n > 0)?;
            DateTime::from_timestamp(observed.unwrap_or(now).timestamp().checked_add(secs)?, 0)
        });
        let remaining = reset.map_or(0, |t| (t - now).num_seconds().max(0));
        result[key] = json!({"utilization":if reset.is_some_and(|t|t<=now){0.0}else{percent},"remaining_seconds":remaining,"resets_at":reset});
    }
    result
}

fn websocket_enabled(extra: Option<&Object>) -> bool {
    let Some(extra) = extra else { return false };
    [
        "openai_oauth_responses_websockets_v2_enabled",
        "responses_websockets_v2_enabled",
        "openai_ws_enabled",
    ]
    .iter()
    .find_map(|key| extra.get(*key)?.as_bool())
    .unwrap_or(false)
}

async fn probe_response_headers(source: &Source) -> Option<Object> {
    let mut headers = oauth_headers(source).ok()?;
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("text/event-stream"),
    );
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::USER_AGENT,
        HeaderValue::from_static(concat!("EasyApi/", env!("CARGO_PKG_VERSION"))),
    );
    let client = client(source, headers).ok()?;
    let request = client
        .post("https://chatgpt.com/backend-api/codex/responses")
        .timeout(Duration::from_secs(15))
        .body(crate::accounts::connection_test::oauth_usage_payload().to_string());
    let response = tokio::time::timeout(Duration::from_secs(10), request.send())
        .await
        .ok()?
        .ok()?;
    let now = DateTime::<Utc>::from(SystemTime::now());
    let (updates, _) =
        crate::accounts::openai_health::quota::codex(response.headers(), now.timestamp());
    (updates.contains_key("codex_5h_used_percent") || updates.contains_key("codex_7d_used_percent"))
        .then_some(updates)
}

pub(crate) async fn openai_usage(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    force: bool,
) -> WebResult<Value> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let original = Source::load(store, &mut tx, actor, id, Operation::Windows).await?;
    tx.commit().await.map_err(Error::from)?;
    let shadow = original.owner_id != id;
    let now: DateTime<Utc> = SystemTime::now().into();
    let info = view(original.row_extra.as_ref(), now);
    let stale = info["updated_at"]
        .as_str()
        .and_then(|s| s.parse::<DateTime<Utc>>().ok())
        .is_none_or(|t| (now - t).num_seconds() >= 600);
    // A read-only API key can inspect cached windows, never send a model probe.
    if !matches!(
        actor,
        AdminCredential::Unrestricted(crate::auth::AdminProof::Session(_))
    ) && !shadow
        && original.scope.is_none()
    {
        return Ok(info);
    }
    if !(force
        || (stale && (shadow || websocket_enabled(original.row_extra.as_ref())))
        || original.rate_limited
        || info["five_hour"].is_null()
        || info["seven_day"].is_null())
        || !store.11.begin(id, force, Duration::from_secs(600))
    {
        return Ok(info);
    }

    // An upstream failure leaves the cached windows visible. Reauthorize even on this path.
    let mut attempted = None;
    let mut updates = None;
    if let Ok(before) = prepare(store, actor, id, Operation::Windows).await {
        if before.owner_id != original.owner_id {
            return Err(CHANGED.into());
        }
        updates = if shadow || original.scope.is_some() || before.scope.is_some() {
            fetch(&before)
                .await
                .ok()
                .and_then(|usage| usage.windows(shadow, SystemTime::now().into()))
        } else {
            use crate::system_tests::{Outcome, Purpose, Request};
            let mut probe = Request::new(Purpose::Quota).for_account(id);
            probe.model = Some("codex-auto-review");
            probe.upstream_path = Some("/v1/responses");
            probe.stream = true;
            let ticket = probe.start(store).await.map_err(Error::from)?;
            let result = probe_response_headers(&before).await;
            ticket
                .finish(store, Outcome::from_success(result.is_some()))
                .await
                .map_err(Error::from)?;
            result
        };
        attempted = Some(before);
    }
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let current = Source::load(store, &mut tx, actor, id, Operation::Windows).await?;
    let before = attempted.as_ref().unwrap_or(&original);
    if !current.same_source(before) {
        return Err(CHANGED.into());
    }
    let now = SystemTime::now().into();
    let mut extra = current.row_extra.clone().unwrap_or_default();
    if let Some(updates) = updates {
        if updates.keys().any(|k| !current.can_replace(before, k)) {
            return Ok(view(Some(&extra), now));
        }
        extra.extend(updates.clone());
        repo::save(store, &mut tx, id, updates).await?;
        tx.commit().await.map_err(Error::from)?;
        let mut info = view(Some(&extra), now);
        info["source"] = "active".into();
        return Ok(info);
    }
    let mut info = view(Some(&extra), now);
    info["error_code"] = "quota_refresh_failed".into();
    info["error"] =
        "Unable to refresh OpenAI quota; displayed values may be from an earlier observation"
            .into();
    Ok(info)
}
