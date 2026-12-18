use super::{
    Config, Error, Result, discovery,
    exchange::{Tokens, bounded_json},
};
use crate::accounts::dto::PrivateFields;
use reqwest::Client;
use serde_json::{Map, Value};
use std::time::{Duration, SystemTime};

enum Failure {
    UnauthorizedClient,
    Rejected,
    Transient,
}

async fn request(
    client: &Client,
    id: &str,
    secret: &str,
    refresh: &str,
) -> std::result::Result<Tokens, Failure> {
    let response = client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh),
            ("client_id", id),
            ("client_secret", secret),
        ])
        .send()
        .await
        .map_err(|_| Failure::Transient)?;
    if response.status().is_success() {
        let tokens: Tokens = bounded_json(response)
            .await
            .map_err(|_| Failure::Transient)?;
        return if tokens.access_token.is_empty() {
            Err(Failure::Rejected)
        } else {
            Ok(tokens)
        };
    }
    let doc: Value = bounded_json(response).await.unwrap_or(Value::Null);
    Err(match doc["error"].as_str() {
        Some("unauthorized_client") => Failure::UnauthorizedClient,
        Some("invalid_grant" | "invalid_client" | "access_denied") => Failure::Rejected,
        _ => Failure::Transient,
    })
}

async fn with_client(
    config: &Config,
    mode: &str,
    client: &Client,
    refresh: &str,
) -> std::result::Result<Tokens, Failure> {
    let registration = config.client(mode).map_err(|_| Failure::Rejected)?;
    for attempt in 0..4 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1 << (attempt - 1))).await;
        }
        match request(client, registration.id, registration.secret, refresh).await {
            Err(Failure::Transient) if attempt < 3 => continue,
            result => return result,
        }
    }
    Err(Failure::Transient)
}

fn updates(tokens: &Tokens, mode: &str) -> Map<String, Value> {
    let mut patch = Map::new();
    patch.insert("access_token".into(), tokens.access_token.clone().into());
    patch.insert("expires_at".into(), tokens.expires_at().to_string().into());
    patch.insert("oauth_type".into(), mode.into());
    for (key, value) in [
        ("refresh_token", &tokens.refresh_token),
        ("token_type", &tokens.token_type),
        ("scope", &tokens.scope),
    ] {
        if !value.is_empty() {
            patch.insert(key.into(), value.clone().into());
        }
    }
    patch
}

pub(in crate::accounts) async fn rotate(
    file: &super::GeminiOAuth,
    fields: &PrivateFields,
    client: &Client,
) -> Result<Map<String, Value>> {
    let text = |key: &str| {
        fields
            .credentials
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    let mode = match text("oauth_type") {
        "" => "code_assist",
        mode => mode,
    };
    let refresh = text("refresh_token");
    if refresh.is_empty() {
        return Err(Error::ProxyFailure(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "",
            "failed to refresh Gemini credentials: no refresh token available",
        ));
    }
    let config = Config::load(file);
    let result = with_client(&config, mode, client, refresh).await;
    let result = match result {
        Err(Failure::UnauthorizedClient)
            if config.studio_enabled() && matches!(mode, "code_assist" | "google_one") =>
        {
            let fallback = if mode == "code_assist" {
                "ai_studio"
            } else {
                "code_assist"
            };
            with_client(&config, fallback, client, refresh)
                .await
                .map_err(|_| Failure::UnauthorizedClient)
        }
        result => result,
    };
    let tokens=result.map_err(|failure| Error::ProxyFailure(axum::http::StatusCode::INTERNAL_SERVER_ERROR,"",match failure{
        Failure::UnauthorizedClient=>"failed to refresh Gemini credentials: OAuth client mismatch; re-authorize the account or restore the original OAuth client",
        _=>"failed to refresh Gemini credentials",
    }))?;
    let mut patch = updates(&tokens, mode);
    let project = text("project_id");
    let mut tier = discovery::tier(mode, text("tier_id"));
    match mode {
        "code_assist" => {
            if project.is_empty() {
                let (id,found)=discovery::project(client,&tokens.access_token).await.ok_or(Error::ProxyFailure(axum::http::StatusCode::INTERNAL_SERVER_ERROR,"","failed to refresh Gemini credentials: failed to auto-detect project_id: empty result"))?;
                patch.insert("project_id".into(), id.into());
                tier = discovery::tier(mode, &found).or(tier);
            }
            patch.insert("tier_id".into(), tier.unwrap_or("gcp_standard").into());
        }
        "google_one" => {
            let now: chrono::DateTime<chrono::Utc> = SystemTime::now().into();
            let cached = fields
                .extra
                .as_ref()
                .and_then(|m| m.get("drive_tier_updated_at"))
                .and_then(Value::as_str)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .is_some_and(|date| now - date.to_utc() <= chrono::Duration::hours(24));
            if !cached
                && let Ok((limit, usage)) =
                    discovery::drive_quota(client, &tokens.access_token).await
            {
                tier = discovery::storage_tier(limit).or(tier);
                patch.insert("drive_storage_limit".into(), limit.into());
                patch.insert("drive_storage_usage".into(), usage.into());
                patch.insert(
                    "drive_tier_updated_at".into(),
                    now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
                        .into(),
                );
            }
            patch.insert("tier_id".into(), tier.unwrap_or("google_one_free").into());
        }
        _ => {}
    }
    if !project.is_empty() {
        patch.insert("project_id".into(), project.into());
    }
    Ok(patch)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_rotation_preserves_refresh_token_and_existing_scope() {
        let tokens: Tokens =
            serde_json::from_value(serde_json::json!({"access_token":"fixture","expires_in":3600}))
                .unwrap();
        let patch = updates(&tokens, "code_assist");
        assert!(!patch.contains_key("refresh_token"));
        assert!(!patch.contains_key("scope"));
        assert!(patch["expires_at"].as_str().unwrap().parse::<i64>().is_ok());
    }
}
