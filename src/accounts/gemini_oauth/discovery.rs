use super::{Error, Result, exchange::read_json};
use reqwest::Client;
use serde_json::{Value, json};
use std::time::Duration;

const LOAD: &str = "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist";
const ONBOARD: &str = "https://cloudcode-pa.googleapis.com/v1internal:onboardUser";
const PROJECTS: &str = "https://cloudresourcemanager.googleapis.com/v1/projects";
const DRIVE: &str = "https://www.googleapis.com/drive/v3/about?fields=storageQuota";

pub(super) fn tier(mode: &str, value: &str) -> Option<&'static str> {
    match (mode, value.trim().to_ascii_lowercase().as_str()) {
        ("google_one", "google_one_free" | "free" | "google_one_basic" | "google_one_standard") => {
            Some("google_one_free")
        }
        ("google_one", "google_ai_pro" | "ai_premium") => Some("google_ai_pro"),
        ("google_one", "google_ai_ultra" | "google_one_unlimited") => Some("google_ai_ultra"),
        (
            "code_assist",
            "gcp_standard" | "standard" | "pro" | "legacy" | "standard-tier" | "pro-tier",
        ) => Some("gcp_standard"),
        ("code_assist", "gcp_enterprise" | "enterprise" | "ultra" | "ultra-tier") => {
            Some("gcp_enterprise")
        }
        ("ai_studio", "aistudio_free") => Some("aistudio_free"),
        ("ai_studio", "aistudio_paid") => Some("aistudio_paid"),
        _ => None,
    }
}

fn object_id(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value["id"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn resource_project(response: &Value) -> Option<&str> {
    response["projects"]
        .as_array()?
        .iter()
        .filter(|p| p["lifecycleState"] == "ACTIVE")
        .filter_map(|p| {
            Some((
                p["projectId"].as_str()?.trim(),
                p["name"].as_str().unwrap_or(""),
            ))
        })
        .filter(|(id, _)| !id.is_empty())
        .min_by_key(|(id, name)| {
            let id = id.to_ascii_lowercase();
            let name = name.to_ascii_lowercase();
            if id.contains("cloud-ai-companion")
                || name.contains("cloud ai companion")
                || name.contains("code assist")
            {
                0
            } else if id.contains("default") || name.contains("default") {
                1
            } else {
                2
            }
        })
        .map(|(id, _)| id)
}

pub(in crate::accounts) async fn project(client: &Client, token: &str) -> Option<(String, String)> {
    let metadata =
        json!({"ideType":"ANTIGRAVITY","platform":"PLATFORM_UNSPECIFIED","pluginType":"GEMINI"});
    let post = |url, body: Value| {
        client
            .post(url)
            .bearer_auth(token)
            .header("content-type", "application/json")
            .body(body.to_string())
    };
    let loaded: Value = read_json(post(LOAD, json!({"metadata":metadata})))
        .await
        .unwrap_or(Value::Null);
    let registered = object_id(&loaded["paidTier"]).or_else(|| object_id(&loaded["currentTier"]));
    let allowed = loaded["allowedTiers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| Some((object_id(t)?, t["isDefault"] == true)))
        .min_by_key(|(_, default)| !*default);
    let selected = registered.or(allowed.map(|(id, _)| id)).unwrap_or("LEGACY");
    if let Some(id) = object_id(&loaded["cloudaicompanionProject"]) {
        return Some((id.into(), selected.into()));
    }
    if registered.is_none() {
        let body = json!({"tierId":selected,"metadata":metadata});
        for attempt in 0..5 {
            let Ok(onboard) = read_json::<Value>(post(ONBOARD, body.clone())).await else {
                break;
            };
            if onboard["done"] == true {
                if let Some(id) = object_id(&onboard["response"]["cloudaicompanionProject"]) {
                    return Some((id.into(), selected.into()));
                }
                break;
            }
            if attempt < 4 {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    let projects = read_json::<Value>(client.get(PROJECTS).bearer_auth(token))
        .await
        .ok()?;
    Some((resource_project(&projects)?.into(), selected.into()))
}

fn decode_drive_quota(body: &Value) -> Option<(i64, i64)> {
    if body.is_null() {
        return Some((0, 0));
    }
    let quota = match body.as_object()?.get("storageQuota") {
        None | Some(Value::Null) => return Some((0, 0)),
        Some(value) => value.as_object()?,
    };
    let bytes = |key: &str| match quota.get(key) {
        None | Some(Value::Null) => Some(0),
        Some(value) => Some(value.as_str()?.parse::<i64>().unwrap_or(0)),
    };
    Some((bytes("limit")?, bytes("usage")?))
}

pub(super) async fn drive_quota(client: &Client, token: &str) -> Result<(i64, i64)> {
    drive_quota_at(client, token, DRIVE).await
}

async fn drive_quota_at(client: &Client, token: &str, url: &str) -> Result<(i64, i64)> {
    for attempt in 0..3 {
        let req = client
            .get(url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(10));
        match req.send().await {
            Ok(response) if response.status() == reqwest::StatusCode::OK => {
                let body = super::exchange::bounded_json(response).await.ok();
                return body
                    .as_ref()
                    .and_then(decode_drive_quota)
                    .ok_or_else(|| Error::GeminiTier("failed to decode response".into()));
            }
            Ok(response)
                if attempt == 2 || !matches!(response.status().as_u16(), 429 | 500 | 502 | 503) =>
            {
                return Err(Error::GeminiTier(format!(
                    "drive API error: status {}",
                    response.status().as_u16()
                )));
            }
            Err(_) if attempt == 2 => break,
            _ => {}
        }
        let jitter = getrandom::u32().unwrap_or(0) % 1000;
        tokio::time::sleep(Duration::from_millis((1000 << attempt) + u64::from(jitter))).await;
    }
    Err(Error::GeminiTier("network error after 3 attempts".into()))
}

pub(super) async fn complete(
    client: &Client,
    token: &str,
    mode: &str,
    project_id: &str,
    tiers: [Option<&str>; 2],
    out: &mut Value,
) -> Result<()> {
    let fallback = tiers.into_iter().flatten().find_map(|t| tier(mode, t));
    let mut id = project_id.to_owned();
    let selected = match mode {
        "ai_studio" => fallback.unwrap_or("aistudio_free"),
        "code_assist" => {
            let mut detected = None;
            if let Some((found, kind)) = project(client, token).await {
                if id.is_empty() {
                    id = found;
                }
                detected = tier(mode, &kind);
            }
            if id.is_empty() {
                return Err(Error::Bad(
                    "Failed to exchange code: missing project_id for Code Assist OAuth: please fill Project ID (optional field) and regenerate the auth URL, or ensure your Google account has an ACTIVE GCP project",
                ));
            }
            detected.or(fallback).unwrap_or("gcp_standard")
        }
        "google_one" => {
            if id.is_empty() {
                id=project(client,token).await.ok_or(Error::Bad("Failed to exchange code: google One accounts require a project_id, failed to auto-detect"))?.0;
            }
            let mut detected = None;
            if let Ok((limit, usage)) = drive_quota(client, token).await {
                out["extra"] = json!({"drive_storage_limit":limit,"drive_storage_usage":usage,
                    "drive_tier_updated_at":chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339_opts(chrono::SecondsFormat::Secs,true)});
                detected = storage_tier(limit);
            }
            detected.or(fallback).unwrap_or("google_one_free")
        }
        _ => return Err(Error::Storage),
    };
    out["tier_id"] = selected.into();
    if !id.is_empty() {
        out["project_id"] = id.into();
    }
    Ok(())
}

pub(super) fn storage_tier(limit: i64) -> Option<&'static str> {
    if limit > 100 * (1_i64 << 40) {
        Some("google_ai_ultra")
    } else if limit >= 2 * (1_i64 << 40) {
        Some("google_ai_pro")
    } else if limit >= 15 * (1_i64 << 30) {
        Some("google_one_free")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn drive_quota_retries_transient_failures_and_redacts_denials() {
        use axum::{
            Router,
            http::{HeaderMap, StatusCode},
            routing::get,
        };
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let server = Router::new().route(
            "/quota",
            get(move |headers: HeaderMap| {
                let index = counter.fetch_add(1, Ordering::SeqCst);
                async move {
                    assert_eq!(headers["authorization"], "Bearer synthetic-drive");
                    match index {
                        0 => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
                        1 => (
                            StatusCode::OK,
                            r#"{"storageQuota":{"limit":"2199023255552","usage":"42"}}"#,
                        ),
                        _ => (StatusCode::FORBIDDEN, "private upstream detail"),
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/quota", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
        let client = Client::builder().no_proxy().build().unwrap();
        assert_eq!(
            drive_quota_at(&client, "synthetic-drive", &url).await.ok(),
            Some((2_i64 << 40, 42))
        );
        assert!(
            matches!(drive_quota_at(&client,"synthetic-drive",&url).await,
            Err(Error::GeminiTier(message)) if message == "drive API error: status 403")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        server.abort();
    }

    #[test]
    fn drive_quota_matches_the_upstream_string_fields() {
        let quota = |v: Value| decode_drive_quota(&json!({"storageQuota":v}));
        assert_eq!(
            quota(json!({"limit":"2199023255552","usage":"17"})),
            Some((2199023255552, 17))
        );
        assert_eq!(
            quota(json!({"limit":"9223372036854775808","usage":null})),
            Some((0, 0))
        );
        assert_eq!(quota(Value::Null), Some((0, 0)));
        assert_eq!(decode_drive_quota(&json!({})), Some((0, 0)));
        for malformed in [json!({"limit":15}), json!({"usage":false}), json!([])] {
            assert_eq!(quota(malformed), None);
        }
        assert_eq!(decode_drive_quota(&json!([])), None);
    }

    #[test]
    fn legacy_tiers_remain_scoped_to_the_original_mode() {
        assert_eq!(tier("code_assist", " ULTRA-TIER "), Some("gcp_enterprise"));
        assert_eq!(tier("google_one", "AI_PREMIUM"), Some("google_ai_pro"));
        assert_eq!(tier("ai_studio", "GCP_STANDARD"), None);
    }

    #[test]
    fn companion_projects_precede_defaults_and_inactive_projects_are_skipped() {
        let projects = json!({"projects":[{"projectId":"old-cloud-ai-companion","lifecycleState":"DELETE_REQUESTED"},
            {"projectId":"default-a","lifecycleState":"ACTIVE"},{"projectId":"team","name":"Code Assist","lifecycleState":"ACTIVE"}]});
        assert_eq!(resource_project(&projects), Some("team"));
    }
}
