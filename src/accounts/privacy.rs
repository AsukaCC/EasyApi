use super::{
    Error, Result, account_id, crypto, dto::PrivateFields, list, oauth_response::bounded_json,
    record_change,
};
use crate::{
    Store,
    auth::{
        Admin, Subject,
        scoped::{AdminCredential, ScopedPermission},
    },
    proxies,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Response,
};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;
use std::time::Duration;

#[derive(Deserialize)]
struct Settings {
    #[serde(rename = "userSettings")]
    settings: Option<Map<String, Value>>,
}
impl Settings {
    fn private(&self) -> bool {
        self.settings
            .as_ref()
            .is_none_or(|s| !s.contains_key("telemetryEnabled"))
    }
}
async fn setting(client: &Client, path: &str, token: &str, body: Value) -> bool {
    let url = format!("https://daily-cloudcode-pa.googleapis.com/v1internal:{path}");
    let Ok(response) = client
        .post(url)
        .bearer_auth(token)
        .header("content-type", "application/json")
        .header("accept", "*/*")
        .body(body.to_string())
        .send()
        .await
    else {
        return false;
    };
    response.status() == StatusCode::OK
        && bounded_json::<Settings>(response)
            .await
            .is_ok_and(|r| r.private())
}
pub(super) async fn antigravity(client: &Client, token: &str, project: &str) -> &'static str {
    let verified = tokio::time::timeout(Duration::from_secs(10), async {
        setting(
            client,
            "setUserSettings",
            token,
            json!({"user_settings":{}}),
        )
        .await
            && !project.is_empty()
            && setting(client, "fetchUserInfo", token, json!({"project":project})).await
    })
    .await
    .unwrap_or(false);
    if verified {
        "privacy_set"
    } else {
        "privacy_set_failed"
    }
}
pub(super) async fn openai(client: &Client, token: &str) -> &'static str {
    let Ok(mut response) = client
        .patch("https://chatgpt.com/backend-api/settings/account_user_setting")
        .query(&[("feature", "training_allowed"), ("value", "false")])
        .bearer_auth(token)
        .header("origin", "https://chatgpt.com")
        .header("referer", "https://chatgpt.com/")
        .header("accept", "application/json")
        .timeout(Duration::from_secs(15))
        .send()
        .await
    else {
        return "training_set_failed";
    };
    if response.status().is_success() {
        return "training_off";
    }
    if matches!(response.status().as_u16(), 403 | 503) {
        let mut body = Vec::new();
        while let Ok(Some(bytes)) = response.chunk().await {
            let n = bytes.len().min(65536 - body.len());
            body.extend_from_slice(&bytes[..n]);
            if body.len() == 65536 {
                break;
            }
        }
        let text = String::from_utf8_lossy(&body);
        if ["cloudflare", "cf-", "Just a moment"]
            .iter()
            .any(|needle| text.contains(needle))
        {
            return "training_set_cf_blocked";
        }
    }
    "training_set_failed"
}

struct Account {
    platform: String,
    proxy: Option<String>,
    fields: PrivateFields,
}
impl Account {
    fn text(&self, key: &str) -> &str {
        self.fields
            .credentials
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    }
    fn mode(&self) -> Option<&Value> {
        self.fields
            .extra
            .as_ref()
            .and_then(|m| m.get("privacy_mode"))
    }
    async fn load(store: &Store, db: &mut SqliteConnection, id: &str) -> Result<Self> {
        let (platform,kind,parent,proxy,envelope):(String,String,Option<String>,Option<String>,Vec<u8>)=
            sqlx::query_as("SELECT a.platform,a.account_type,a.parent_account_id,a.proxy_id,d.envelope FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL")
                .bind(id).fetch_optional(db).await?.ok_or(Error::ProxyFailure(StatusCode::NOT_FOUND,"","Account not found"))?;
        if kind != "oauth" {
            return Err(Error::Bad("Only OAuth accounts support privacy setting"));
        }
        if !super::managed_platform(&platform) {
            return Err(Error::Bad(
                "Only OpenAI and Antigravity OAuth accounts support privacy setting",
            ));
        }
        let account = Self {
            platform,
            proxy,
            fields: crypto::open(&store.1, id, &envelope)?,
        };
        if parent.is_some() || account.text("access_token").is_empty() {
            return Err(Error::Bad("Cannot set privacy: missing access_token"));
        }
        Ok(account)
    }
}

pub(super) struct CreationScope {
    pub fingerprint: String,
    pub platform: String,
    pub permissions: std::collections::BTreeSet<&'static str>,
}

enum Authority<'a> {
    Session(&'a Subject),
    Refresh(&'a super::connection_test::ProbeActor),
    Creator(&'a AdminCredential, Option<&'a CreationScope>),
}

impl Authority<'_> {
    async fn authorize(&self, db: &mut SqliteConnection, id: &str) -> Result<()> {
        match self {
            Self::Refresh(actor) => actor.authorize(db, id).await,
            Self::Session(who) => proxies::authorize_write(db, who).await,
            Self::Creator(AdminCredential::Key(key), Some(scope)) => {
                let (owner, policy) = key.verified_policy(db).await.map_err(|_| Error::Denied)?;
                if policy.full_access
                    || key.receipt_scope(&policy).map_err(|_| Error::Denied)? != scope.fingerprint
                    || !crate::admin_compliance::accepted_on(db, &owner).await?
                {
                    return Err(Error::Denied);
                }
                let (platform,kind):(String,String)=sqlx::query_as("SELECT platform,account_type FROM managed_upstream_accounts WHERE id=? AND deleted_at IS NULL AND parent_account_id IS NULL").bind(id).fetch_optional(&mut *db).await?.ok_or(Error::Denied)?;
                let groups: Vec<String> = sqlx::query_scalar(
                    "SELECT group_id FROM upstream_account_groups WHERE account_id=?",
                )
                .bind(id)
                .fetch_all(db)
                .await?;
                if platform == scope.platform
                    && kind == "oauth"
                    && scope
                        .permissions
                        .iter()
                        .all(|p| policy.allows_account(p, &platform, &kind, &groups))
                    && groups.iter().all(|g| {
                        policy.allows_account_group("accounts.create", &platform, &kind, &groups, g)
                    })
                {
                    Ok(())
                } else {
                    Err(Error::Denied)
                }
            }
            Self::Creator(_, Some(_)) => Err(Error::Denied),
            Self::Creator(actor, None) => {
                super::openai_oauth::authorized(db, actor, ScopedPermission::FullAccess)
                    .await
                    .map(|_| ())
                    .map_err(|_| Error::Denied)
            }
        }
    }
}

pub(super) fn after_create(
    store: Store,
    actor: AdminCredential,
    ids: Vec<String>,
    scope: Option<CreationScope>,
) {
    if ids.is_empty() {
        return;
    }
    tokio::spawn(async move {
        for id in ids {
            let _ = apply_with(
                &store,
                Authority::Creator(&actor, scope.as_ref()),
                &id,
                false,
            )
            .await;
        }
    });
}

pub(super) async fn apply_for_creator(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
) -> Result<Value> {
    apply_with(store, Authority::Creator(actor, None), id, true).await
}

pub(super) async fn apply(store: &Store, who: &Subject, id: &str, force: bool) -> Result<Value> {
    apply_with(store, Authority::Session(who), id, force).await
}

pub(super) async fn after_refresh(
    store: &Store,
    actor: &super::connection_test::ProbeActor,
    id: &str,
) -> Result<Value> {
    apply_with(store, Authority::Refresh(actor), id, false).await
}

async fn apply_with(
    store: &Store,
    authority: Authority<'_>,
    id: &str,
    force: bool,
) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    authority.authorize(&mut tx, id).await?;
    let before = Account::load(store, &mut tx, id).await?;
    let already_set = before.mode().is_some_and(|v| {
        !matches!(
            v.as_str().unwrap_or("").trim(),
            "training_set_failed" | "training_set_cf_blocked"
        )
    });
    if !force && already_set {
        let row = list::detail(&mut tx, store, id).await?;
        tx.commit().await?;
        return Ok(row);
    }
    let (endpoint, builder) =
        proxies::privacy_client_on(&mut tx, &store.1, before.proxy.as_deref()).await?;
    tx.commit().await?;
    let client = builder.and_then(|b| b.build().ok());
    let token = before.text("access_token");
    let mode = match client {
        Some(client) => openai(&client, token).await,
        None => "training_set_failed",
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    authority.authorize(&mut tx, id).await?;
    let mut current = Account::load(store, &mut tx, id).await?;
    if current.platform != before.platform
        || current.proxy != before.proxy
        || current.text("access_token") != token
        || current.text("project_id") != before.text("project_id")
        || current.mode() != before.mode()
        || proxies::privacy_client_on(&mut tx, &store.1, current.proxy.as_deref())
            .await?
            .0
            != endpoint
    {
        return Err(Error::ProxyFailure(
            StatusCode::CONFLICT,
            "ACCOUNT_PRIVACY_CONFLICT",
            "account changed during privacy update",
        ));
    }
    save_mode(&mut tx, store, id, &mut current.fields, mode).await?;
    let result = list::detail(&mut tx, store, id).await?;
    tx.commit().await?;
    Ok(result)
}
pub(super) async fn save_mode(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    fields: &mut PrivateFields,
    mode: &str,
) -> Result<()> {
    fields
        .extra
        .get_or_insert_with(Map::new)
        .insert("privacy_mode".into(), mode.into());
    sqlx::query("UPDATE upstream_account_data SET envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?")
        .bind(crypto::seal(&store.1,id,fields)?).bind(id).execute(&mut *db).await?;
    record_change(db, id).await
}

pub(super) async fn manual(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
) -> Result<Response> {
    Ok(proxies::success(
        apply(&store, &who, &account_id(&raw)?, true).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_antigravity_responses_require_telemetry_field_to_be_absent() {
        for body in [
            json!({}),
            json!({"userSettings":null}),
            json!({"userSettings":{"unrelated":true}}),
        ] {
            assert!(serde_json::from_value::<Settings>(body).unwrap().private());
        }
        for value in [Value::Null, false.into(), true.into()] {
            assert!(
                !serde_json::from_value::<Settings>(
                    json!({"userSettings":{"telemetryEnabled":value}})
                )
                .unwrap()
                .private()
            );
        }
        assert!(serde_json::from_value::<Settings>(json!({"userSettings":"invalid"})).is_err());
    }
}
