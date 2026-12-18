mod remote;
mod sync;
mod write;
pub(super) use sync::confirm;

use super::{Error, Result, crypto};
use crate::{
    Store, admin_compliance,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    response::{Response, Result as WebResult},
};
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::HashMap;

#[derive(Default, Deserialize)]
#[serde(
    default,
    rename_all = "camelCase",
    bound(deserialize = "T: Deserialize<'de> + Default")
)]
struct AccountLists<T = Account> {
    #[serde(deserialize_with = "proxies::null_default")]
    claude_accounts: Vec<T>,
    #[serde(deserialize_with = "proxies::null_default")]
    claude_console_accounts: Vec<T>,
    #[serde(
        rename = "openaiOAuthAccounts",
        deserialize_with = "proxies::null_default"
    )]
    openai_oauth_accounts: Vec<T>,
    #[serde(
        rename = "openaiResponsesAccounts",
        deserialize_with = "proxies::null_default"
    )]
    openai_responses_accounts: Vec<T>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Account {
    #[serde(deserialize_with = "proxies::null_default")]
    id: String,
    #[serde(deserialize_with = "proxies::null_default")]
    kind: String,
    #[serde(deserialize_with = "proxies::null_default")]
    name: String,
    #[serde(rename = "authType")]
    auth_type: Option<String>,
}

#[derive(Deserialize)]
struct LocalMetadata {
    extra: Option<CrsExtra>,
}

#[derive(Deserialize)]
struct CrsExtra {
    crs_account_id: Option<Value>,
}

async fn existing_ids(
    store: &Store,
    db: &mut SqliteConnection,
) -> Result<HashMap<String, Option<String>>> {
    let mut rows = sqlx::query_as::<_, (String, Vec<u8>)>(
        "SELECT a.id,d.envelope FROM managed_upstream_accounts a
         JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.deleted_at IS NULL AND a.parent_account_id IS NULL",
    )
    .fetch(db);
    let mut ids = HashMap::new();
    while let Some((id, blob)) = rows.try_next().await? {
        let meta: LocalMetadata = crypto::open_json(&store.1, &id, &blob)?;
        if let Some(value) = meta.extra.and_then(|e| e.crs_account_id) {
            let key = match value {
                Value::String(s) => s,
                value => value.to_string(),
            };
            if !key.is_empty() {
                ids.entry(key)
                    .and_modify(|entry| *entry = None)
                    .or_insert(Some(id));
            }
        }
    }
    Ok(ids)
}

impl AccountLists {
    fn classify(self, ids: &HashMap<String, Option<String>>) -> Value {
        let mut new = Vec::new();
        let mut existing = Vec::new();
        for (rows, platform, kind) in [
            (self.openai_oauth_accounts, "openai", Some("oauth")),
            (self.openai_responses_accounts, "openai", Some("apikey")),
        ] {
            for row in rows {
                let name = match row.name.trim() {
                    "" => format!("CRS {}", row.id),
                    name => name.to_owned(),
                };
                let account_type = kind
                    .or_else(|| {
                        row.auth_type
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or("oauth");
                let bucket = if ids.contains_key(&row.id) {
                    &mut existing
                } else {
                    &mut new
                };
                bucket.push(
                    json!({"crs_account_id":row.id, "kind":row.kind, "name":name,
                    "platform":platform, "type":account_type}),
                );
            }
        }
        json!({"new_accounts":new, "existing_accounts":existing})
    }
}

pub(in crate::accounts) async fn authorize(
    actor: &AdminCredential,
    db: &mut SqliteConnection,
) -> WebResult<()> {
    let id = actor.actor_on(db, ScopedPermission::FullAccess).await?;
    if !admin_compliance::accepted_on(db, &id)
        .await
        .map_err(Error::from)?
    {
        return Err(admin_compliance::locked().into());
    }
    Ok(())
}

async fn request<T: serde::de::DeserializeOwned + AsRef<remote::Input>>(
    store: &Store,
    actor: &AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> WebResult<T> {
    {
        let mut db = store.0.acquire().await.map_err(Error::from)?;
        authorize(actor, &mut db).await?;
    }
    let input: T = serde_json::from_slice(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request: base_url, username and password are required"))?;
    let login = input.as_ref();
    if login.base_url.is_empty() || login.username.is_empty() || login.password.is_empty() {
        return Err(
            Error::Bad("Invalid request: base_url, username and password are required").into(),
        );
    }
    Ok(input)
}

pub(super) async fn preview(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> WebResult<Response> {
    let input = request(&store, &actor, body).await?;
    let remote = remote::preview(&store, input).await?;
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    authorize(&actor, &mut tx).await?;
    let ids = existing_ids(&store, &mut tx).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(proxies::success(remote.classify(&ids)))
}

#[cfg(test)]
mod tests;
