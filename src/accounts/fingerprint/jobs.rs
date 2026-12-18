//! Admission and cancellation use the account's encrypted snapshot and history together.
pub(super) mod queue;
mod sampler;
mod state;
mod wire;
use super::{Actor, Error, Options, Store, account_id, now, picker, writer};
use crate::{
    accounts::dispatch, auth::scoped::AdminCredential, personal_keys::fingerprint::selected,
    proxies,
};
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::{Response, Result},
};
use chrono::Duration;
use serde_json::{Value, json};
use state::Account;

fn changed() -> Error {
    Error::ProxyFailure(
        StatusCode::CONFLICT,
        "MODEL_FINGERPRINT_CHANGED",
        "The account test has changed; refresh before cancelling",
    )
}
pub(super) async fn start(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    body: std::result::Result<Json<Options>, JsonRejection>,
) -> Result<Response> {
    let id = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    let Json(options) = body.map_err(|_| Error::Bad("Invalid model selection"))?;
    if options.model_id.is_empty() || options.model_id.chars().count() > 100 {
        return Err(Error::Bad("Invalid model selection").into());
    }
    Ok(proxies::success(
        submit(&store, Actor::Admin(&actor), &id, options).await?,
    ))
}

pub(super) async fn submit(
    store: &Store,
    actor: Actor<'_>,
    id: &str,
    mut options: Options,
) -> Result<Value> {
    let scheduled = matches!(actor, Actor::Scheduled(_));
    let mut preparation_failed = false;
    options.model_id = options.model_id.trim().into();
    let mut catalog: Option<picker::Catalog> = None;
    loop {
        let mut tx = store
            .0
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(Error::from)?;
        let at = now();
        let owner = actor.owner(&mut tx, id, at, true).await?;
        let account = Account::load(&mut tx, store, id, at).await?;
        options.validate_start_model()?;
        let reason = account.reason(store, id, at);
        if reason.is_none() {
            super::super::protection::validate_integrity(account.extra())
                .map_err(super::super::protection::invalid_integrity)?;
        }
        if reason.is_none() && account.protected() {
            return Err(Error::ProxyFailure(
                StatusCode::NOT_IMPLEMENTED,
                "",
                "This account protection mode is not yet supported for model fingerprinting",
            )
            .into());
        }
        let group = match selected(&mut tx, &owner, id, &options.api_key_id, at).await {
            Ok(group) => Some(group),
            Err(_) if scheduled => {
                preparation_failed = true;
                None
            }
            Err(e) => return Err(e.into()),
        };
        if state::leased(&account.current(), at)? {
            return Err(Error::ProxyFailure(
                StatusCode::CONFLICT,
                "MODEL_FINGERPRINT_RUNNING",
                "An account fingerprint test is already queued or running",
            )
            .into());
        }
        if reason.is_none() && !preparation_failed {
            if let Some(found) = &catalog {
                found.recheck(&mut tx, id).await?;
                if let Err(e) = options.validate(found) {
                    if !scheduled {
                        return Err(e.into());
                    }
                    preparation_failed = true;
                }
            } else {
                tx.commit().await.map_err(Error::from)?;
                match picker::catalog(
                    store,
                    actor,
                    id,
                    &options.api_key_id,
                    Some((&options.model_id, &options.protocol)),
                )
                .await
                {
                    Ok(found) => catalog = Some(found),
                    Err(_) if scheduled => preparation_failed = true,
                    Err(e) => return Err(e),
                }
                continue;
            }
        }
        let snapshot =
            options.snapshot(&owner, group, reason, at, scheduled, preparation_failed)?;
        if let Actor::Scheduled(plan) = actor {
            plan.advance(&mut tx, store, at, &snapshot).await?;
        }
        account.save(&mut tx, store, id, &snapshot, false).await?;
        tx.commit().await.map_err(Error::from)?;
        return Ok(state::response(snapshot, at)?);
    }
}

pub(super) async fn cancel(
    State(store): State<Store>,
    actor: AdminCredential,
    Path((raw, job)): Path<(String, String)>,
) -> Result<Response> {
    let account_id = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    let job = crate::accounts::account_id(&job).map_err(|_| Error::Bad("Invalid test ID"))?;
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    writer(&mut tx, &actor).await?;
    let at = now();
    let account = Account::load(&mut tx, &store, &account_id, at).await?;
    let mut raw = account.current();
    if raw["id"].as_str() != Some(&job) {
        return Err(changed().into());
    }
    if state::pending(&raw) {
        raw["status"] = "cancelled".into();
        raw["error"] = "".into();
        raw["queue_reason"] = "".into();
        raw["finished_at"] = json!(at);
        account
            .save(&mut tx, &store, &account_id, &raw, true)
            .await?;
    }
    let result = state::response(raw, at)?;
    tx.commit().await.map_err(Error::from)?;
    if result == Value::Null {
        return Err(changed().into());
    }
    Ok(proxies::success(result))
}

impl Options {
    fn validate_start_model(&self) -> Result<()> {
        let model = self.model_id.as_str();
        if model.is_empty() || model.len() > 100 || model.contains(['\r', '\n', '*']) {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "INVALID_MODEL",
                "Select a text model",
            )
            .into());
        }
        if dispatch::retired(model) {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "MODEL_RETIRED",
                "GPT-5.4 and GPT-5.5 model families have been retired",
            )
            .into());
        }
        if !picker::text_model(model) {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "INVALID_MODEL",
                "Model fingerprinting requires an available text model",
            )
            .into());
        }
        Ok(())
    }
    fn snapshot(
        &self,
        owner: &str,
        group: Option<String>,
        reason: Option<&str>,
        at: chrono::DateTime<chrono::Utc>,
        scheduled: bool,
        preparation_failed: bool,
    ) -> Result<Value> {
        let job = uuid::Uuid::new_v4().to_string();
        let mut snapshot = json!({
            "id":job,"model":self.model_id,"status":"queued","queue_reason":reason.unwrap_or("workers_busy"),
            "sampling_mode":"independent","total":crate::modeltrace::QUERY_COUNT,"completed":0,"valid":0,"started_at":at,"expires_at":at+Duration::hours(24),
            "user_id":owner,"reasoning_effort":self.reasoning_effort,
            "protocol":if self.protocol.is_empty(){"auto"}else{&self.protocol}
        });
        if let Some(group) = group {
            snapshot["group_id"] = group.into();
            snapshot["api_key_id"] = uuid::Uuid::parse_str(&self.api_key_id)
                .map_err(|_| Error::Storage)?
                .to_string()
                .into();
        }
        if scheduled {
            snapshot["source"] = "scheduled".into()
        } else if reason.is_none() {
            snapshot["source"] = "manual".into()
        }
        let skip = reason.filter(|s| *s != "account_busy");
        if preparation_failed || skip.is_some() {
            snapshot["status"] = if skip.is_some() { "skipped" } else { "failed" }.into();
            snapshot["error"] = skip.unwrap_or("preparation_failed").into();
            snapshot["finished_at"] = json!(at);
            snapshot.as_object_mut().unwrap().remove("queue_reason");
        }
        Ok(snapshot)
    }
}

pub(super) async fn running_owner(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    id: &str,
    job: &str,
    owner: &str,
    key: &str,
    at: chrono::DateTime<chrono::Utc>,
) -> Result<String> {
    let snapshot = Account::load(db, store, id, at).await?.current();
    if snapshot["status"] != "running"
        || snapshot["id"] != job
        || snapshot["user_id"] != owner
        || snapshot["api_key_id"] != key
        || !state::leased(&snapshot, at)?
    {
        return Err(changed().into());
    }
    Ok(owner.to_owned())
}
