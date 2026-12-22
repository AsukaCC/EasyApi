//! The latest result travels with the account. Historical runs are a separate ledger.
mod jobs;
mod repo;
mod retention;
mod schedule;
mod snapshot;
use super::models::fingerprint as picker;
use crate::{
    Store,
    accounts::{Error, account_id},
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::http::StatusCode;
use axum::{
    Router,
    extract::{Path, Query, State},
    response::{Response, Result},
    routing::get,
};
use chrono::{DateTime, Utc};
pub(super) use jobs::queue::run as run_queue;
pub(super) use repo::prune;
pub(super) use repo::archived_result;
pub(super) use schedule::due::scan as submit_due;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqliteConnection;
pub(super) fn router() -> Router<Store> {
    Router::new()
        .route(
            "/api/v1/admin/accounts/{id}/model-fingerprint",
            get(latest).post(jobs::start),
        )
        .route(
            "/api/v1/admin/accounts/{id}/model-fingerprint/{job_id}/cancel",
            axum::routing::post(jobs::cancel),
        )
        .route(
            "/api/v1/admin/accounts/{id}/model-fingerprint/schedule",
            get(schedule::get).put(schedule::put),
        )
        .route(
            "/api/v1/admin/accounts/{id}/model-fingerprint/models",
            get(super::models::fingerprint::list),
        )
        .route(
            "/api/v1/admin/accounts/{id}/model-fingerprint/api-keys",
            get(keys),
        )
        .route(
            "/api/v1/admin/accounts/{id}/model-fingerprint/history",
            get(history),
        )
}
fn now() -> DateTime<Utc> {
    DateTime::from(std::time::SystemTime::now())
}

pub(super) fn list_snapshot(raw: &serde_json::Value) -> Option<serde_json::Value> {
    let snapshot = snapshot::Snapshot::visible(raw.clone(), now()).ok()??;
    public_snapshot(snapshot)
}

fn public_snapshot(snapshot: snapshot::Snapshot) -> Option<serde_json::Value> {
    let mut value = json!(snapshot);
    let fields = value.as_object_mut()?;
    for key in ["api_key_id", "user_id", "group_id"] {
        fields.remove(key);
    }
    Some(value)
}

async fn access(
    db: &mut SqliteConnection,
    actor: &AdminCredential,
    id: &str,
    write: bool,
) -> Result<(String, bool)> {
    let (permission, action) = if write {
        (
            ScopedPermission::FingerprintWrite,
            "accounts.fingerprint.write",
        )
    } else {
        (
            ScopedPermission::FingerprintRead,
            "accounts.fingerprint.read",
        )
    };
    let (owner, policy) = actor.policy_on(db, permission).await?;
    if let Some(policy) = policy {
        super::edit::scoped::authorize_action(db, id, &policy, action).await?;
        return Ok((owner, true));
    }
    Ok((owner, false))
}

pub(in crate::accounts) fn private(data: serde_json::Value) -> Response {
    let mut response = proxies::success(data);
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}

async fn latest(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
) -> Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let id = account_id(&id).map_err(|_| Error::Bad("Invalid account ID"))?;
    let (owner, restricted) = access(&mut tx, &actor, &id, false).await?;
    let mut result = repo::latest(&mut tx, &store, &id, now()).await?;
    if restricted && let Some(item) = result.as_mut() {
        item.redact_for(&owner);
    }
    tx.commit().await.map_err(Error::from)?;
    Ok(private(json!(result)))
}

#[derive(Deserialize)]
struct Paging {
    page: Option<String>,
    page_size: Option<String>,
}

async fn history(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    Query(p): Query<Paging>,
) -> Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let id = account_id(&id).map_err(|_| Error::Bad("Invalid account ID"))?;
    let (owner, restricted) = access(&mut tx, &actor, &id, false).await?;
    let page = p
        .page
        .as_deref()
        .unwrap_or("1")
        .parse::<i64>()
        .unwrap_or(0)
        .max(1);
    let size = p
        .page_size
        .as_deref()
        .unwrap_or("10")
        .parse::<i64>()
        .unwrap_or(0)
        .clamp(1, 100);
    let (total, mut items) = repo::history(&mut tx, &store, &id, page, size, now()).await?;
    if restricted {
        for item in &mut items {
            item.redact_for(&owner);
        }
    }
    tx.commit().await.map_err(Error::from)?;
    Ok(private(
        json!({"items":items,"total":total,"page":page,"page_size":size}),
    ))
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    search: String,
}
async fn keys(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    Query(p): Query<Search>,
) -> Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let account = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    let (owner, _) = access(&mut tx, &actor, &account, true).await?;
    let items = crate::personal_keys::fingerprint::choices(
        &mut tx,
        &store,
        &owner,
        &account,
        &p.search,
        now(),
    )
    .await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(private(json!(items)))
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Options {
    api_key_id: String,
    model_id: String,
    protocol: String,
    reasoning_effort: String,
}
impl Options {
    fn validate(&mut self, catalog: &picker::Catalog) -> crate::accounts::Result<()> {
        let bad = |code, msg| Error::ProxyFailure(StatusCode::BAD_REQUEST, code, msg);
        let model = &self.model_id;
        if catalog.native() {
            self.protocol = "native".into();
        } else if self.protocol.is_empty() {
            self.protocol = "auto".into();
        }
        let entry = catalog
            .models
            .as_array()
            .and_then(|models| {
                models
                    .iter()
                    .find(|entry| entry["id"].as_str() == Some(model.as_str()))
            })
            .ok_or(bad(
                "INVALID_MODEL",
                "Select a model from the account's synchronized upstream catalog",
            ))?;
        if !self.reasoning_effort.is_empty()
            && !entry["reasoning_levels"].as_array().is_some_and(|levels| {
                levels
                    .iter()
                    .any(|v| v.as_str() == Some(self.reasoning_effort.as_str()))
            })
        {
            return Err(bad(
                "INVALID_REASONING_EFFORT",
                "Reasoning effort is not supported by this model",
            ));
        }
        Ok(())
    }
}

async fn writer(db: &mut SqliteConnection, actor: &AdminCredential) -> Result<String> {
    let owner = actor.actor_on(db, ScopedPermission::FullAccess).await?;
    if !crate::admin_compliance::accepted_on(db, &owner)
        .await
        .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    Ok(owner)
}

#[derive(Clone, Copy)]
pub(in crate::accounts) enum Actor<'a> {
    Admin(&'a AdminCredential),
    ScheduleEditor(&'a AdminCredential),
    Running {
        store: &'a Store,
        job: &'a str,
        owner: &'a str,
        key: &'a str,
    },
    Scheduled(&'a schedule::due::Due),
}
impl Actor<'_> {
    pub(in crate::accounts) async fn owner(
        self,
        db: &mut SqliteConnection,
        id: &str,
        at: DateTime<Utc>,
        write: bool,
    ) -> Result<String> {
        match self {
            Self::ScheduleEditor(actor) => {
                let (owner, _) = access(db, actor, id, true).await?;
                if write
                    && !crate::admin_compliance::accepted_on(db, &owner)
                        .await
                        .map_err(Error::from)?
                {
                    return Err(crate::admin_compliance::locked().into());
                }
                Ok(owner)
            }
            Self::Admin(actor) if write => writer(db, actor).await,
            Self::Admin(actor) => Ok(actor.actor_on(db, ScopedPermission::FullAccess).await?),
            Self::Running {
                store,
                job,
                owner,
                key,
            } if !write => jobs::running_owner(store, db, id, job, owner, key, at).await,
            Self::Running { .. } => Err(Error::Storage.into()),
            Self::Scheduled(plan) => plan.owner(db, id, at).await,
        }
    }
}
