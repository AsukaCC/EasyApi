use super::{Error, Result, dto};
use crate::accounts::oauth_response::bounded_json;
use axum::http::StatusCode;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::{Duration, SystemTime};

pub(in crate::accounts) const ORIGINS: [&str; 2] = [
    "https://cloudcode-pa.googleapis.com",
    "https://daily-cloudcode-pa.googleapis.com",
];
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

fn failure(message: &'static str) -> Error {
    Error::ProxyFailure(StatusCode::INTERNAL_SERVER_ERROR, "", message)
}

#[derive(Deserialize)]
pub(in crate::accounts) struct Tokens {
    access_token: String,
    expires_in: i64,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    token_type: String,
}

async fn exchange(client: &Client, refresh: &str) -> Result<Tokens> {
    let read = |key| std::env::var(key).unwrap_or_default().trim().to_owned();
    let id = read("ANTIGRAVITY_OAUTH_CLIENT_ID");
    let secret = read("ANTIGRAVITY_OAUTH_CLIENT_SECRET");
    if id.is_empty() || secret.is_empty() {
        return Err(failure("Antigravity OAuth client is not configured"));
    }
    for attempt in 0..4 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1 << (attempt - 1))).await;
        }
        let response = match client
            .post(TOKEN_URL)
            .form(&[
                ("client_id", id.as_str()),
                ("client_secret", secret.as_str()),
                ("refresh_token", refresh),
                ("grant_type", "refresh_token"),
            ])
            .send()
            .await
        {
            Ok(response) => response,
            Err(error) if error.is_connect() || error.is_timeout() => {
                return Err(failure("proxy unavailable"));
            }
            Err(_) => continue,
        };
        if response.status() == StatusCode::OK {
            if let Ok(tokens) = bounded_json::<Tokens>(response).await
                && !tokens.access_token.is_empty()
            {
                return Ok(tokens);
            }
        } else {
            let body: Value = bounded_json(response).await.unwrap_or(Value::Null);
            if matches!(
                body["error"].as_str(),
                Some("invalid_grant" | "invalid_client" | "unauthorized_client" | "access_denied")
            ) {
                return Err(failure("Antigravity token refresh rejected"));
            }
        }
    }
    Err(failure("Antigravity token refresh failed after retries"))
}

async fn call(
    client: &Client,
    token: &str,
    url: &str,
    body: &Value,
) -> std::result::Result<Value, Option<u16>> {
    let response = client
        .post(url)
        .bearer_auth(token)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|_| None)?;
    if response.status() != StatusCode::OK {
        return Err(Some(response.status().as_u16()));
    }
    bounded_json(response).await
}

pub(in crate::accounts) fn fallback(status: Option<u16>) -> bool {
    matches!(status, None | Some(404 | 408 | 429 | 500..=599))
}
pub(in crate::accounts) async fn load(
    client: &Client,
    token: &str,
    origins: &[&str],
) -> Option<Value> {
    let body =
        json!({"metadata":{"ideType":"ANTIGRAVITY","ideVersion":"1.23.2","ideName":"antigravity"}});
    for origin in origins {
        match call(
            client,
            token,
            &format!("{origin}/v1internal:loadCodeAssist"),
            &body,
        )
        .await
        {
            Ok(doc) => return Some(doc),
            Err(code) if fallback(code) => continue,
            _ => break,
        }
    }
    None
}
async fn onboard(client: &Client, token: &str, tier: &str, origins: &[&str]) -> Option<String> {
    let body = json!({"tierId":tier,"metadata":{"ideType":"ANTIGRAVITY","platform":"PLATFORM_UNSPECIFIED","pluginType":"GEMINI"}});
    for origin in origins {
        let url = format!("{origin}/v1internal:onboardUser");
        for _ in 0..5 {
            let reply = match call(client, token, &url, &body).await {
                Ok(doc) => doc,
                Err(code) if fallback(code) => break,
                _ => return None,
            };
            if reply["done"] == true {
                let field = &reply["response"]["cloudaicompanionProject"];
                return field
                    .as_str()
                    .or_else(|| field["id"].as_str())
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned);
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
    None
}

fn plan(doc: &Value) -> String {
    let raw = ["paidTier", "currentTier"]
        .into_iter()
        .filter_map(|key| doc[key]["id"].as_str())
        .find(|s| !s.is_empty())
        .unwrap_or("");
    let plan = match raw.trim().to_ascii_lowercase().as_str() {
        "" | "free-tier" => "Free",
        "g1-pro-tier" => "Pro",
        "g1-ultra-tier" => "Ultra",
        _ => raw,
    };
    if plan == "Free"
        && doc["ineligibleTiers"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
    {
        "Abnormal".into()
    } else {
        plan.into()
    }
}

pub(in crate::accounts) async fn project(
    client: &Client,
    token: &str,
) -> (Option<String>, Option<String>) {
    project_from(client, token, &ORIGINS).await
}

async fn project_from(
    client: &Client,
    token: &str,
    origins: &[&str],
) -> (Option<String>, Option<String>) {
    let mut last_plan = None;
    for attempt in 0..4 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1 << (attempt - 1))).await;
        }
        let Some(doc) = load(client, token, origins).await else {
            continue;
        };
        last_plan = Some(plan(&doc));
        if let Some(id) = doc["cloudaicompanionProject"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            return (Some(id.into()), last_plan);
        }
        let tier = doc["allowedTiers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["isDefault"] == true)
            .filter_map(|t| t["id"].as_str())
            .map(str::trim)
            .find(|s| !s.is_empty());
        if let Some(tier) = tier
            && let Some(id) = onboard(client, token, tier, origins).await
        {
            return (Some(id), last_plan);
        }
    }
    (None, last_plan)
}

pub(in crate::accounts) async fn validate(client: &Client, refresh: &str) -> Result<Value> {
    let tokens = exchange(client, refresh).await?;
    Ok(token_info(client, tokens).await)
}

pub(in crate::accounts) async fn exchange_code(
    client: &Client,
    form: &[(&str, &str)],
) -> Result<Tokens> {
    const FAILED: Error = Error::Bad("Token 交换失败: token 交换失败");
    let response = client
        .post(TOKEN_URL)
        .form(form)
        .send()
        .await
        .map_err(|_| FAILED)?;
    if response.status() != StatusCode::OK {
        return Err(FAILED);
    }
    let tokens: Tokens = bounded_json(response).await.map_err(|_| FAILED)?;
    if tokens.access_token.is_empty() {
        return Err(FAILED);
    }
    Ok(tokens)
}

pub(in crate::accounts) async fn token_info(client: &Client, tokens: Tokens) -> Value {
    let now = chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp();
    let mut info = json!({
        "access_token": tokens.access_token, "refresh_token": tokens.refresh_token,
        "token_type": tokens.token_type, "expires_in": tokens.expires_in,
        "expires_at": now.saturating_add(tokens.expires_in).saturating_sub(300)
    });
    let user = client
        .get("https://www.googleapis.com/oauth2/v2/userinfo")
        .bearer_auth(&tokens.access_token)
        .send()
        .await;
    if let Ok(response) = user
        && response.status() == StatusCode::OK
        && let Ok(user) = bounded_json::<Value>(response).await
        && let Some(email) = user["email"].as_str().filter(|s| !s.is_empty())
    {
        info["email"] = email.into();
    }
    let (id, plan) = project(client, &tokens.access_token).await;
    crate::accounts::privacy::antigravity(
        client,
        &tokens.access_token,
        id.as_deref().unwrap_or(""),
    )
    .await;
    if let Some(id) = id {
        info["project_id"] = id.into();
    }
    if let Some(plan) = plan {
        info["plan_type"] = plan.into();
    }
    info
}

fn patch(
    tokens: Tokens,
    now: i64,
    original: &Map<String, Value>,
    found: Option<String>,
    plan: Option<String>,
) -> (Map<String, Value>, bool) {
    let old = |key: &str| {
        original
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    let project = found.as_deref().unwrap_or_else(|| old("project_id"));
    let mut fields = Map::from_iter([
        ("access_token".into(), tokens.access_token.into()),
        (
            "expires_at".into(),
            now.saturating_add(tokens.expires_in)
                .saturating_sub(300)
                .to_string()
                .into(),
        ),
    ]);
    for (key, value) in [
        ("refresh_token", tokens.refresh_token.as_str()),
        ("token_type", &tokens.token_type),
        ("email", old("email")),
        ("project_id", project),
        ("plan_type", plan.as_deref().unwrap_or("")),
    ] {
        if !value.is_empty() {
            fields.insert(key.to_string(), value.into());
        }
    }
    (fields, project.is_empty())
}

pub(in crate::accounts) async fn rotate(
    fields: &dto::PrivateFields,
    client: &Client,
    lookup_project: bool,
) -> Result<(Map<String, Value>, bool)> {
    let refresh = fields
        .credentials
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or(failure("无可用的 refresh_token"))?;
    let tokens = exchange(client, refresh).await?;
    let now = chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp();
    let (id, plan) = if lookup_project {
        project(client, &tokens.access_token).await
    } else {
        (None, None)
    };
    Ok(patch(tokens, now, &fields.credentials, id, plan))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn project_lookup_uses_the_default_tier_and_nested_onboarding_result() {
        use axum::{Json, Router, http::HeaderMap, routing::post};
        let app = Router::new()
            .route("/v1internal:loadCodeAssist", post(|| async {
                Json(json!({"paidTier":{"id":"g1-pro-tier"},"allowedTiers":[
                    {"id":"ignored","isDefault":false},{"id":" standard ","isDefault":true}
                ]}))
            }))
            .route("/v1internal:onboardUser", post(|headers: HeaderMap, body: String| async move {
                let request: Value = serde_json::from_str(&body).unwrap();
                assert_eq!(request["tierId"], "standard");
                assert_eq!(headers["authorization"], "Bearer fixture-access");
                Json(json!({"done":true,"response":{"cloudaicompanionProject":{"id":" fixture-project "}}}))
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::builder().no_proxy().build().unwrap();
        let (id, plan) = project_from(&client, "fixture-access", &[&url]).await;
        assert_eq!(id.as_deref(), Some("fixture-project"));
        assert_eq!(plan.as_deref(), Some("Pro"));
        server.abort();
    }

    #[test]
    fn failed_lookup_uses_original_project_and_only_warns_when_both_are_missing() {
        let tokens = || Tokens {
            access_token: "synthetic".into(),
            refresh_token: String::new(),
            token_type: String::new(),
            expires_in: 120,
        };
        let mut original = Map::new();
        let (fields, warning) = patch(tokens(), 1000, &original, None, None);
        assert!(warning);
        assert_eq!(fields["expires_at"], "820");
        assert!(!fields.contains_key("refresh_token"));
        original.insert("project_id".into(), "fixture-project".into());
        let (fields, warning) = patch(tokens(), 1000, &original, None, Some("Pro".into()));
        assert!(!warning);
        assert_eq!(fields["project_id"], "fixture-project");
        assert_eq!(fields["plan_type"], "Pro");
    }
}
