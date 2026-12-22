use super::Input;
use crate::{
    Store,
    accounts::{
        Error,
        dto::Object,
        openai_oauth::{
            authorized,
            browser::{self, Callback},
        },
        privacy,
        refresh::openai,
    },
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::{Response, Result},
};
use serde::Deserialize;

#[derive(Default, Deserialize)]
struct Create {
    #[serde(flatten)]
    callback: Callback,
    name: Option<String>,
    concurrency: Option<i32>,
    priority: Option<i32>,
    group_ids: Option<Vec<String>>,
    expires_at: Option<i64>,
    subscription_deadline_at: Option<i64>,
}

impl Create {
    fn account(self, info: Object) -> crate::accounts::Result<Input> {
        let credentials = openai::account_credentials(info)?;
        let name = self
            .name
            .filter(|s| !s.is_empty())
            .or_else(|| credentials.get("email")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "OpenAI OAuth Account".into());
        Ok(Input {
            name,
            platform: "openai".into(),
            kind: "oauth".into(),
            credentials,
            notes: None,
            extra: None,
            proxy_id: self.callback.proxy_id,
            group_ids: self.group_ids,
            concurrency: self.concurrency.unwrap_or_default(),
            priority: self.priority.unwrap_or_default(),
            rate_multiplier: None,
            load_factor: None,
            expires_at: self.expires_at,
            subscription_deadline_at: self.subscription_deadline_at,
            auto_pause_on_expired: None,
            upstream_billing_probe_enabled: None,
        })
    }
}

pub(in crate::accounts) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let request = serde_json::from_slice::<Option<Create>>(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?
        .unwrap_or_default();
    let (info, proxy) = request.callback.redeem(&store, &actor, "").await?;
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    authorized(&mut tx, &actor, ScopedPermission::FullAccess).await?;
    if browser::proxy_on(&store, &mut tx, request.callback.proxy_id.as_deref()).await? != proxy {
        return Err(Error::ProxyFailure(
            StatusCode::CONFLICT,
            "ACCOUNT_PROXY_CHANGED",
            "proxy changed during code exchange",
        )
        .into());
    }
    let account = request
        .account(info)?
        .insert(&mut tx, &store, false)
        .await?;
    let id = account["id"].as_str().ok_or(Error::Storage)?.to_owned();
    tx.commit().await.map_err(Error::from)?;
    privacy::after_create(store, actor, vec![id], None);
    Ok(proxies::success(account))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::crypto;
    use serde_json::json;

    #[tokio::test]
    async fn code_creation_stores_credential_format_and_returns_redacted_group_binding() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db")).await.unwrap();
        let group = uuid::Uuid::now_v7().to_string();
        sqlx::query("INSERT INTO groups(id,name,platform) VALUES(?,'openai-default','openai')")
            .bind(&group)
            .execute(&store.0)
            .await
            .unwrap();
        for (input, email, name, priority) in [
            (
                json!({"name":" supplied ","priority":8}),
                Some("sample@example.test"),
                " supplied ",
                8,
            ),
            (
                json!({"concurrency":2}),
                Some("sample@example.test"),
                "sample@example.test",
                0,
            ),
            (json!({}), None, "OpenAI OAuth Account", 0),
        ] {
            let access = format!("fixture-{}", uuid::Uuid::now_v7());
            let mut info=json!({"access_token":access,"refresh_token":"","expires_in":123,"expires_at":1700000000,"privacy_mode":"training_off"}).as_object().unwrap().clone();
            if let Some(email) = email {
                info.insert("email".into(), email.into());
            }
            let request: Create = serde_json::from_value(input).unwrap();
            let mut tx = store.0.begin().await.unwrap();
            let account = request
                .account(info)
                .ok()
                .unwrap()
                .insert(&mut tx, &store, false)
                .await
                .ok()
                .unwrap();
            let id = account["id"].as_str().unwrap();
            assert_eq!(account["name"], name);
            assert_eq!(account["priority"], priority);
            assert_eq!(account["group_ids"], json!([group]));
            assert!(!account.to_string().contains(&access));
            let sealed: Vec<u8> =
                sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await
                    .unwrap();
            assert!(!sealed.windows(access.len()).any(|p| p == access.as_bytes()));
            let fields = crypto::open(&store.1, id, &sealed).ok().unwrap();
            assert_eq!(fields.credentials["access_token"], access);
            assert_eq!(fields.credentials["expires_at"], "2023-11-14T22:13:20Z");
            for absent in ["expires_in", "privacy_mode", "refresh_token"] {
                assert!(!fields.credentials.contains_key(absent));
            }
            tx.commit().await.unwrap();
        }
    }
}
