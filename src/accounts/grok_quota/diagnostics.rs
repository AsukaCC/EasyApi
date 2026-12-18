//! Compare saved mappings to the last catalog observed for this account and endpoint.
use crate::{
    Store,
    accounts::{
        connection_test,
        dto::{Object, PrivateFields},
        header_overrides, models, probe_account,
    },
};
use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, time::SystemTime};

pub(in crate::accounts) fn models_url(
    store: &Store,
    kind: &str,
    credentials: &Object,
    default: &str,
) -> Option<Url> {
    let raw = credentials
        .get("base_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let policy = &store.8.url_allowlist;
    let base = match kind {
        "oauth" => {
            let mut url = connection_test::grok_responses_endpoint(raw, default, policy)?;
            let path = url.path().strip_suffix("/responses")?.to_owned();
            url.set_path(&path);
            url
        }
        "apikey" | "upstream" => {
            let mut url = Url::parse(if raw.is_empty() {
                "https://api.x.ai"
            } else {
                raw
            })
            .ok()?;
            url.set_password(None).ok()?;
            url.set_username("").ok()?;
            policy.validated_base(url.as_str())?
        }
        _ => return None,
    };
    Some(models::openai_endpoint(base, "/models"))
}

fn public_endpoint(url: &Url) -> String {
    let mut endpoint = url.clone();
    endpoint.set_query(None);
    endpoint.set_fragment(None);
    let _ = endpoint.set_password(None);
    let _ = endpoint.set_username("");
    endpoint.as_str().trim_end_matches('/').to_owned()
}

pub(in crate::accounts) fn scope(id: &str, kind: &str, url: &Url) -> Value {
    let endpoint = public_endpoint(url);
    let mut canonical = endpoint.clone();
    if let Some(query) = url.query().filter(|s| !s.is_empty()) {
        canonical.push('?');
        canonical.push_str(query);
    }
    let fingerprint = hex::encode(Sha256::digest(format!("{canonical}\n{id}\n{kind}")));
    json!({"endpoint":endpoint,"fingerprint":fingerprint,"account_id":id,"account_type":kind})
}

fn short(model: &str) -> &str {
    let trimmed = model.trim();
    for prefix in ["xai/", "x-ai/", "grok/"] {
        if trimmed
            .get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
        {
            return trimmed[prefix.len()..].trim();
        }
    }
    trimmed
}

fn bare(model: &str) -> bool {
    short(model).eq_ignore_ascii_case("grok") || short(model).eq_ignore_ascii_case("grok-latest")
}

fn observed_id(model: &str) -> &str {
    if bare(model) {
        return model.trim();
    }
    let id = short(model);
    super::text_alias(&id.to_ascii_lowercase()).unwrap_or(id)
}

fn mapping(requested: &str, target: &str, state: &str, listed: &HashSet<&str>) -> Value {
    let mut item = json!({"requested":requested,"status":"unverifiable"});
    let target = target.trim();
    if target.is_empty() || requested.contains('*') || target.contains('*') {
        return item;
    }
    let upstream = observed_id(target);
    item["upstream"] = upstream.into();
    let id = short(target).to_ascii_lowercase();
    let media = id.starts_with("imagine")
        || matches!(
            id.as_str(),
            "grok-imagine" | "grok-imagine-1" | "grok-imagine-edit"
        )
        || ["grok-imagine-image", "tts", "stt"]
            .iter()
            .any(|p| id.starts_with(p))
        || [
            "voice", "realtime", "audio", "video", "-tts", "-stt", "/tts", "/stt",
        ]
        .iter()
        .any(|p| id.contains(p));
    item["status"] = (if media {
        "out_of_scope"
    } else if bare(target) {
        "unverifiable"
    } else if matches!(state, "fresh" | "stale") && listed.contains(upstream) {
        "listed"
    } else if state == "fresh" && super::text_alias(&id).is_some() {
        "not_listed"
    } else {
        "unverifiable"
    })
    .into();
    item
}

fn stamp(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str()?.trim().parse().ok()
}

fn last_attempt(attempt: &Value, safe: &impl Fn(&str) -> bool) -> Option<Value> {
    let start = stamp(&attempt["started_at"])?;
    let end = stamp(&attempt["finished_at"])?;
    if end < start
        || !matches!(
            attempt["status"].as_str()?,
            "success" | "failed" | "configured_fallback"
        )
    {
        return None;
    }
    let mut out = json!({"started_at":attempt["started_at"],"finished_at":attempt["finished_at"],"status":attempt["status"]});
    if matches!(
        attempt["error_code"].as_str(),
        Some(
            "configuration"
                | "http_error"
                | "transport"
                | "invalid_response"
                | "empty_catalog"
                | "too_large"
                | "persistence"
        )
    ) {
        out["error_code"] = attempt["error_code"].clone();
    }
    let saved = &attempt["scope"];
    if let (Some(id), Some(kind), Some(hash), Some(url)) = (
        saved["account_id"]
            .as_str()
            .filter(|s| uuid::Uuid::try_parse(s).is_ok()),
        saved["account_type"]
            .as_str()
            .filter(|s| matches!(*s, "oauth" | "apikey")),
        saved["fingerprint"]
            .as_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
        saved["endpoint"]
            .as_str()
            .and_then(|s| Url::parse(s).ok())
            .filter(|u| matches!(u.scheme(), "https" | "http") && u.has_host()),
    ) {
        let endpoint = public_endpoint(&url);
        if safe(&endpoint) {
            out["scope"] =
                json!({"account_id":id,"account_type":kind,"fingerprint":hash,"endpoint":endpoint});
        }
    }
    Some(out)
}

pub(in crate::accounts) fn view(
    store: &Store,
    id: &str,
    kind: &str,
    fields: &PrivateFields,
    default: &str,
) -> Value {
    let current = models_url(store, kind, &fields.credentials, default);
    let active_scope = current
        .as_ref()
        .map(|url| scope(id, kind, url))
        .unwrap_or_default();
    let headers = header_overrides::effective(&fields.credentials);
    let safe = |s: &str| {
        !probe_account::echoes_secret(&fields.credentials, current.as_ref(), None, &headers, s)
    };
    let snapshot = fields
        .extra
        .as_ref()
        .and_then(|m| m.get("grok_observed_models"))
        .unwrap_or(&Value::Null);
    let models: Vec<_> = snapshot["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| !s.trim().is_empty() && safe(s))
        .collect();
    let now = DateTime::<Utc>::from(SystemTime::now());
    let fetched = stamp(&snapshot["fetched_at"]).filter(|t| *t <= now);
    let saved_hash = snapshot["scope"]["fingerprint"]
        .as_str()
        .filter(|s| !s.trim().is_empty());
    let state = match (active_scope["fingerprint"].as_str(), saved_hash, fetched) {
        (Some(actual), Some(saved), Some(t)) if !models.is_empty() => {
            if actual != saved {
                "source_changed"
            } else if now - t >= chrono::Duration::hours(6) {
                "stale"
            } else {
                "fresh"
            }
        }
        _ => "unknown",
    };
    let listed = models.iter().map(|id| observed_id(id)).collect();
    let mappings: Vec<_> = models::model_map(fields.credentials.get("model_mapping"))
        .iter()
        .filter(|(k, v)| !k.trim().is_empty() && safe(k) && safe(v))
        .map(|(k, v)| mapping(k, v, state, &listed))
        .collect();
    let mut result = json!({"state":state,"models":models,"mappings":mappings});
    if let Some(endpoint) = active_scope["endpoint"].as_str().filter(|s| safe(s)) {
        result["endpoint"] = endpoint.into();
    }
    if stamp(&snapshot["fetched_at"]).is_some() {
        result["fetched_at"] = snapshot["fetched_at"].clone();
    }
    if let Some(end) = fetched.and_then(|t| t.checked_add_signed(chrono::Duration::hours(6))) {
        result["expires_at"] = end.to_rfc3339_opts(SecondsFormat::AutoSi, true).into();
    }
    if let Some(last) = last_attempt(&snapshot["last_attempt"], &safe) {
        result["last_attempt"] = last;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn freshness_is_scoped_to_the_account_and_endpoint() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).await.unwrap();
        let id = uuid::Uuid::now_v7().to_string();
        let default = "https://cli-chat-proxy.grok.com/v1";
        let mut fields: PrivateFields = serde_json::from_value(json!({
            "credentials":{"access_token":"synthetic-redaction","model_mapping":{
                "present":"XAI/CustomCase","absent":"composer-2.5","other":"customcase"}}
        }))
        .unwrap();
        let url = models_url(&store, "oauth", &fields.credentials, default).unwrap();
        let current = scope(&id, "oauth", &url);
        let now = DateTime::<Utc>::from(SystemTime::now());
        for (age, scope, state, present, absent) in [
            (1, current.clone(), "fresh", "listed", "not_listed"),
            (7, current.clone(), "stale", "listed", "unverifiable"),
            (
                1,
                scope(&id, "apikey", &url),
                "source_changed",
                "unverifiable",
                "unverifiable",
            ),
            (-1, current, "unknown", "unverifiable", "unverifiable"),
        ] {
            let snapshot = json!({"models":["CustomCase","synthetic-redaction"],"fetched_at":now-chrono::Duration::hours(age),"scope":scope});
            fields
                .extra
                .get_or_insert_with(Default::default)
                .insert("grok_observed_models".into(), snapshot);
            let diag = view(&store, &id, "oauth", &fields, default);
            assert_eq!(diag["state"], state);
            assert_eq!(diag["models"], json!(["CustomCase"]));
            let mappings = &diag["mappings"];
            assert_eq!(mappings[0]["status"], absent);
            assert_eq!(mappings[1]["status"], "unverifiable");
            assert_eq!(mappings[2]["status"], present);
            assert!(!diag.to_string().contains("synthetic-redaction"));
        }
    }
}
