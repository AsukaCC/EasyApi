//! Validate a personal access token before creating an OpenAI OAuth account.
use super::Input;
use crate::{
    Store,
    accounts::{Error, dto::Object, oauth_response, openai_oauth::authorized, refresh::openai},
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::{Response, Result},
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Number, Value};
use sha2::{Digest, Sha256};
use std::time::SystemTime;

#[derive(Deserialize)]
struct Create {
    access_token: String,
    name: Option<String>,
    notes: Option<String>,
    proxy_id: Option<String>,
    group_ids: Option<Vec<String>>,
    concurrency: Option<i32>,
    priority: Option<i32>,
    rate_multiplier: Option<Number>,
    load_factor: Option<i32>,
    expires_at: Option<i64>,
    subscription_deadline_at: Option<i64>,
    auto_pause_on_expired: Option<bool>,
    credential_extras: Option<Object>,
    extra: Option<Object>,
    skip_default_group_bind: Option<bool>,
}

impl Create {
    fn validate(&self) -> crate::accounts::Result<()> {
        if self.access_token.is_empty() {
            return Err(Error::Bad("Invalid request: access_token is required"));
        }
        super::codex_options::validate(
            self.extra.as_ref(),
            self.concurrency,
            self.priority,
            self.rate_multiplier.as_ref(),
            self.load_factor,
        )
    }
    fn account(self, mut credentials: Object, now: DateTime<Utc>) -> Input {
        super::codex_options::merge_extras(&mut credentials, self.credential_extras.as_ref());
        let name = self
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| credentials.get("email").and_then(Value::as_str))
            .unwrap_or("Codex PAT Account")
            .to_owned();
        let mut extra = self.extra.unwrap_or_default();
        for key in ["import_source", "auth_provider"] {
            extra.insert(key.into(), "codex_personal_access_token".into());
        }
        extra.insert(
            "access_token_sha256".into(),
            hex::encode(Sha256::digest(self.access_token.trim().as_bytes())).into(),
        );
        extra.insert(
            "imported_at".into(),
            now.to_rfc3339_opts(SecondsFormat::Secs, true).into(),
        );
        Input {
            name,
            platform: "openai".into(),
            kind: "oauth".into(),
            credentials,
            notes: self.notes,
            extra: Some(extra),
            proxy_id: self.proxy_id,
            group_ids: self.group_ids,
            concurrency: self.concurrency.unwrap_or(3),
            priority: self.priority.unwrap_or(50),
            rate_multiplier: self.rate_multiplier,
            load_factor: self.load_factor,
            expires_at: self.expires_at,
            subscription_deadline_at: self.subscription_deadline_at,
            auto_pause_on_expired: self.auto_pause_on_expired,
            upstream_billing_probe_enabled: None,
        }
    }
}

async fn selected(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    raw: Option<&str>,
) -> crate::accounts::Result<Option<reqwest::Url>> {
    match raw {
        Some(raw) => proxies::oauth_proxy_url(db, &store.1, raw)
            .await?
            .map(Some)
            .ok_or(Error::ProxyFailure(
                StatusCode::NOT_FOUND,
                "PROXY_NOT_FOUND",
                "proxy not found",
            )),
        None => Ok(None),
    }
}

pub(in crate::accounts) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let request: Create = serde_json::from_slice(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?;
    request.validate()?;
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    authorized(&mut tx, &actor, ScopedPermission::FullAccess).await?;
    let proxy = selected(&store, &mut tx, request.proxy_id.as_deref()).await?;
    tx.commit().await.map_err(Error::from)?;
    let client = oauth_response::client(proxy.as_ref().map(reqwest::Url::as_str))?;
    let identity = openai::verify_pat(&client, &request.access_token).await?;
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    authorized(&mut tx, &actor, ScopedPermission::FullAccess).await?;
    if selected(&store, &mut tx, request.proxy_id.as_deref()).await? != proxy {
        return Err(Error::ProxyFailure(
            StatusCode::CONFLICT,
            "ACCOUNT_PROXY_CHANGED",
            "proxy changed during token validation",
        )
        .into());
    }
    let skip = request.skip_default_group_bind.unwrap_or(false);
    let account = request
        .account(identity, SystemTime::now().into())
        .insert(&mut tx, &store, skip)
        .await?;
    let id = account["id"].as_str().ok_or(Error::Storage)?.to_owned();
    tx.commit().await.map_err(Error::from)?;
    crate::accounts::privacy::after_create(store, actor, vec![id], None);
    Ok(proxies::success(account))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::crypto;
    use serde_json::json;

    #[tokio::test]
    async fn verified_pat_creation_preserves_local_settings_and_default_group_choice() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).await.unwrap();
        let group = uuid::Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'openai-default','openai')")
            .bind(&group)
            .execute(&store.0)
            .await
            .unwrap();
        for (skip, explicit) in [(false, false), (true, false), (true, true)] {
            let token = format!("at-fixture-{}", uuid::Uuid::now_v7());
            let mut raw = json!({"access_token": token,"name":"  ","skip_default_group_bind":skip,
                "credential_extras":{" Access_Token ":"bad","EMAIL":"ignored"," agent_private_key ":"ignored","model_mapping":{"alias":"model"}},
                "extra":{"import_source":"ignored","privacy_mode":"training_off","openai_long_context_billing_enabled":true}});
            if explicit {
                raw["group_ids"] = json!([group]);
            }
            let req: Create = serde_json::from_value(raw).unwrap();
            req.validate().ok().unwrap();
            let identity = json!({"auth_mode":"personalAccessToken","openai_auth_mode":"personal_access_token","email":"operator@example.test","access_token":token,"plan_type":"plus"});
            let mut tx = store.0.begin().await.unwrap();
            let result = req
                .account(
                    identity.as_object().unwrap().clone(),
                    DateTime::from_timestamp(1000, 0).unwrap(),
                )
                .insert(&mut tx, &store, skip)
                .await
                .ok()
                .unwrap();
            let id = result["id"].as_str().unwrap();
            assert_eq!(result["name"], "operator@example.test");
            assert_eq!(result["concurrency"], 3);
            assert_eq!(result["priority"], 50);
            assert!(!result.to_string().contains(&token));
            let expected = if !skip || explicit {
                json!([group])
            } else {
                json!([])
            };
            assert_eq!(result["group_ids"], expected);
            let sealed: Vec<u8> =
                sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await
                    .unwrap();
            assert!(!sealed.windows(token.len()).any(|p| p == token.as_bytes()));
            let fields = crypto::open(&store.1, id, &sealed).ok().unwrap();
            assert_eq!(fields.credentials["access_token"], token);
            assert_eq!(fields.credentials["email"], "operator@example.test");
            assert_eq!(fields.credentials["model_mapping"]["alias"], "model");
            assert!(!fields.credentials.contains_key("agent_private_key"));
            let extra = fields.extra.unwrap();
            assert_eq!(extra["import_source"], "codex_personal_access_token");
            assert_eq!(extra["imported_at"], "1970-01-01T00:16:40Z");
            assert_eq!(
                extra["access_token_sha256"],
                hex::encode(Sha256::digest(token.as_bytes()))
            );
            tx.commit().await.unwrap();
        }
    }
}
