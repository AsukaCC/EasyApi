use super::request::{ManifestError, ManifestRequest};
use crate::{
    Store,
    accounts::{
        Result,
        temp_rules::{self, Change},
    },
};
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use serde_json::{Map, Value};

#[derive(PartialEq, Eq)]
pub(super) struct Owner {
    pub id: String,
    pub tag: Vec<u8>,
    pub refreshable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rejection {
    Revoked,
    Unauthorized,
    Expired,
}

impl Rejection {
    pub(super) fn classify(bytes: &[u8]) -> Self {
        let doc = serde_json::from_slice::<Value>(bytes).unwrap_or(Value::Null);
        let code = |v: &Value| {
            v["error"]["code"]
                .as_str()
                .map(str::trim)
                .unwrap_or("")
                .to_owned()
        };
        let mut reason = code(&doc);
        if reason.is_empty()
            && let Some(raw) = doc["error"]["message"].as_str().map(str::trim)
            && raw.starts_with('{')
            && let Some((head, _)) = raw.rsplit_once('}')
            && let Ok(inner) = serde_json::from_str::<Value>(&raw[..head.len() + 1])
        {
            reason = code(&inner);
        }
        match reason.as_str() {
            "token_invalidated" | "token_revoked" => Self::Revoked,
            _ if doc["detail"] == "Unauthorized" => Self::Unauthorized,
            _ => Self::Expired,
        }
    }
}

impl Owner {
    pub(super) async fn reject(&self, store: &Store, reason: Rejection) -> Result<()> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        self.reject_on(&mut tx, store, reason).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(super) async fn reject_on(
        &self,
        db: &mut sqlx::SqliteConnection,
        store: &Store,
        reason: Rejection,
    ) -> Result<()> {
        let now: i64 = sqlx::query_scalar("SELECT unixepoch()")
            .fetch_one(&mut *db)
            .await?;
        let change = match reason {
            Rejection::Revoked => Change::AuthError(
                "Token revoked (401): account authentication permanently revoked".into(),
            ),
            Rejection::Unauthorized => Change::AuthError(
                "Unauthorized (401): account authentication failed permanently".into(),
            ),
            Rejection::Expired if !self.refreshable => Change::AuthError(
                "Authentication failed (401): refresh_token missing, cannot recover".into(),
            ),
            Rejection::Expired => Change::Account {
                until: now.saturating_add(store.8.oauth_401_minutes().saturating_mul(60)),
                reason: "Authentication failed (401): invalid or expired credentials".into(),
            },
        };
        temp_rules::apply_on(db, store, &self.id, &self.tag, change, now).await
    }
}

pub(in crate::accounts) fn account_headers(credentials: &Map<String, Value>) -> Option<HeaderMap> {
    let mut headers = HeaderMap::new();
    let account = credentials
        .get("chatgpt_account_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !account.is_empty() {
        let mut account = HeaderValue::from_str(account).ok()?;
        account.set_sensitive(true);
        headers.insert("chatgpt-account-id", account);
    }
    if credentials
        .get("chatgpt_account_is_fedramp")
        .is_some_and(|v| {
            v == true
                || v.as_f64().is_some_and(|n| n != 0.0)
                || v.as_str()
                    .is_some_and(|s| matches!(s.trim(), "1" | "t" | "T" | "true" | "True" | "TRUE"))
        })
    {
        headers.insert("x-openai-fedramp", HeaderValue::from_static("true"));
    }
    Some(headers)
}

pub(super) fn request(
    credentials: &Map<String, Value>,
    owner: Owner,
    proxy: Option<reqwest::Url>,
    version: &str,
    effective: &str,
    allow_private: bool,
) -> std::result::Result<ManifestRequest, ManifestError> {
    let text = |key: &str| {
        credentials
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    if text("auth_mode").eq_ignore_ascii_case("agentIdentity") {
        return Err(ManifestError::Unsupported);
    }
    let token = text("access_token");
    if token.is_empty() {
        return Err(ManifestError::Local(
            "account has no Codex backend access token",
        ));
    }
    let mut bearer = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| ManifestError::Local("invalid Codex access token header"))?;
    bearer.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(AUTHORIZATION, bearer);
    headers.extend(
        account_headers(credentials).ok_or(ManifestError::Local("invalid Codex account header"))?,
    );
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    headers.insert(
        USER_AGENT,
        HeaderValue::from_static(crate::settings::codex_versions::MANIFEST_AGENT),
    );
    headers.insert(
        "version",
        HeaderValue::from_str(effective).expect("validated ASCII version"),
    );
    let mut url = reqwest::Url::parse("https://chatgpt.com/backend-api/codex/models")
        .expect("static manifest URL");
    url.query_pairs_mut().append_pair("client_version", version);
    Ok(ManifestRequest {
        url,
        headers,
        proxy,
        owner: Some(owner),
        allow_private,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bearer_uses_official_destination_and_ignores_custom_provider_overrides() {
        let creds = json!({"base_url":"https://unused.invalid","access_token":" synthetic ","chatgpt_account_id":"fixture-account",
            "chatgpt_account_is_fedramp":"true","header_overrides":{"Authorization":"invalid"}});
        let owner = Owner {
            id: "fixture".into(),
            tag: vec![],
            refreshable: false,
        };
        let request = request(
            creds.as_object().unwrap(),
            owner,
            None,
            "0.1.0",
            "0.157.2",
            false,
        )
        .unwrap();
        assert_eq!(
            request.url.as_str(),
            "https://chatgpt.com/backend-api/codex/models?client_version=0.1.0"
        );
        assert_eq!(request.headers[AUTHORIZATION], "Bearer synthetic");
        assert!(request.headers[AUTHORIZATION].is_sensitive());
        assert_eq!(request.headers["chatgpt-account-id"], "fixture-account");
        assert_eq!(request.headers["x-openai-fedramp"], "true");
        assert_eq!(request.headers["version"], "0.157.2");
        assert!(request.headers.get("if-none-match").is_none());
    }

    #[test]
    fn oauth_rejection_preserves_only_the_reason_category() {
        for (doc, expected) in [
            (
                json!({"error":{"code":"token_revoked"}}),
                Rejection::Revoked,
            ),
            (
                json!({"error":{"message":"{\"error\":{\"code\":\"token_invalidated\"}} trailing"}}),
                Rejection::Revoked,
            ),
            (json!({"detail":"Unauthorized"}), Rejection::Unauthorized),
            (
                json!({"error":{"code":"token_expired"}}),
                Rejection::Expired,
            ),
        ] {
            assert_eq!(
                Rejection::classify(&serde_json::to_vec(&doc).unwrap()),
                expected
            );
        }
    }
}
