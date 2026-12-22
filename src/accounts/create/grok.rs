use super::Input;
use crate::{
    Store,
    accounts::{Error, dto::Object, grok_quota, refresh::grok},
    auth::scoped::AdminCredential,
    proxies,
};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    response::{Response, Result},
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Create {
    #[serde(flatten)]
    callback: grok::browser::Callback,
    name: Option<String>,
    concurrency: Option<i32>,
    priority: Option<i32>,
    group_ids: Option<Vec<String>>,
}

pub(in crate::accounts) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let request: Create = serde_json::from_slice(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?;
    let (info, access) = request.callback.redeem(&store, &actor).await?;
    let name = request
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| info.get("email")?.as_str().filter(|s| !s.is_empty()))
        .unwrap_or("Grok OAuth Account")
        .to_owned();
    let input = Input {
        name,
        platform: "grok".into(),
        kind: "oauth".into(),
        credentials: grok::credentials(info, &Object::new())?,
        proxy_id: request.callback.proxy_id,
        group_ids: request.group_ids,
        concurrency: request.concurrency.unwrap_or_default(),
        priority: request.priority.unwrap_or_default(),
        notes: None,
        extra: None,
        rate_multiplier: None,
        load_factor: None,
        expires_at: None,
        subscription_deadline_at: None,
        auto_pause_on_expired: None,
        upstream_billing_probe_enabled: None,
    };
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    access.check(&store, &mut tx, &actor).await?;
    let account = input.insert(&mut tx, &store, false).await?;
    let id = account["id"].as_str().ok_or(Error::Storage)?;
    tx.commit().await.map_err(Error::from)?;
    grok_quota::import_probe::schedule(&store, &actor, id);
    Ok(proxies::success(account))
}
