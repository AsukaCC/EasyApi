use super::{Error, Result, dto};
use axum::http::StatusCode;
use reqwest::{Client, RequestBuilder};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::{Duration, SystemTime};

pub(in crate::accounts) const TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
pub(in crate::accounts) const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const INVALID_RESPONSE: Error = Error::ProxyFailure(
    StatusCode::INTERNAL_SERVER_ERROR,
    "",
    "invalid token refresh response",
);

fn request(client: &Client, refresh_token: &str) -> RequestBuilder {
    client.post(TOKEN_URL)
        .timeout(Duration::from_secs(60))
        .header("accept","application/json, text/plain, */*")
        .header("content-type","application/json")
        .body(json!({"grant_type":"refresh_token","refresh_token":refresh_token,"client_id":CLIENT_ID}).to_string())
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    expires_in: i64,
    #[serde(default)]
    token_type: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

impl Tokens {
    fn into_patch(self, now: i64) -> Result<Map<String, Value>> {
        if self.access_token.trim().is_empty() {
            return Err(INVALID_RESPONSE);
        }
        let expires_at = now.checked_add(self.expires_in).ok_or(INVALID_RESPONSE)?;
        let mut patch = Map::from_iter([
            ("access_token".into(), self.access_token.into()),
            ("token_type".into(), self.token_type.into()),
            ("expires_in".into(), self.expires_in.to_string().into()),
            ("expires_at".into(), expires_at.to_string().into()),
        ]);
        for (name, value) in [("refresh_token", self.refresh_token), ("scope", self.scope)] {
            if let Some(value) = value.filter(|s| !s.trim().is_empty()) {
                patch.insert(name.into(), value.into());
            }
        }
        Ok(patch)
    }
}

pub(super) async fn rotate(
    fields: &dto::PrivateFields,
    client: &Client,
) -> Result<Map<String, Value>> {
    let token = fields
        .credentials
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .ok_or(Error::ProxyFailure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "",
            "no refresh token available",
        ))?;
    let response = request(client, token).send().await.map_err(|_| {
        Error::ProxyFailure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "",
            "token refresh request failed",
        )
    })?;
    if !response.status().is_success() {
        return Err(Error::ProxyFailure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "",
            "token refresh rejected by provider",
        ));
    }
    let tokens: Tokens = crate::accounts::oauth_response::bounded_json(response)
        .await
        .map_err(|_| INVALID_RESPONSE)?;
    tokens.into_patch(chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sends_json_and_applies_only_supplied_rotations() {
        let req = request(&Client::new(), "fixture-before").build().unwrap();
        assert_eq!(req.method(), reqwest::Method::POST);
        assert_eq!(req.url().as_str(), TOKEN_URL);
        assert_eq!(req.headers()["content-type"], "application/json");
        let body: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"client_id":CLIENT_ID,"grant_type":"refresh_token","refresh_token":"fixture-before"})
        );
        let mut reply = json!({"access_token":"fixture-access","expires_in":90,"token_type":"bearer","scope":"  "});
        let patch = serde_json::from_value::<Tokens>(reply.clone())
            .unwrap()
            .into_patch(1000)
            .ok()
            .unwrap();
        assert_eq!(patch["expires_at"], "1090");
        assert_eq!(patch["expires_in"], "90");
        assert!(!patch.contains_key("scope"));
        assert!(!patch.contains_key("refresh_token"));
        reply["refresh_token"] = "fixture-after".into();
        reply["scope"] = "user:inference".into();
        let rotated = serde_json::from_value::<Tokens>(reply)
            .unwrap()
            .into_patch(1000)
            .ok()
            .unwrap();
        assert_eq!(rotated["refresh_token"], "fixture-after");
        assert_eq!(rotated["scope"], "user:inference");
    }
}

// The caller authorizes the selected key in this same account snapshot.
pub(in crate::accounts) async fn rotate_due_token(
    store: &crate::Store,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
    expected: &[u8],
    missing_only: bool,
) -> Result<()> {
    let account = super::Account::load(&mut tx, id).await?;
    if account.platform != "anthropic"
        || account.kind != "oauth"
        || account.envelope != expected
        || account.parent_account_id.is_some()
    {
        return Err(super::CHANGED);
    }
    let fields = crate::accounts::crypto::open(&store.1, id, &account.envelope)?;
    let has_token = fields
        .credentials
        .get("access_token")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    if has_token
        && (missing_only
            || super::grok::expiry(&fields.credentials).is_some_and(|end| {
                end > chrono::DateTime::<chrono::Utc>::from(SystemTime::now())
                    + chrono::Duration::minutes(3)
            }))
        || fields
            .credentials
            .get("refresh_token")
            .and_then(Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
    {
        return Err(super::CHANGED);
    }
    super::rotate_selected_oauth(store, tx, id, account, fields, false).await
}
