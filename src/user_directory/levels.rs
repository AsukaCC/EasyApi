//! HTTP adapter for level rules. Authorize before reporting ID or body errors.
mod members;
mod profiles;
mod rules;
mod tiers;
use super::{Error, Result, success, user_id};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
};
use axum::{
    Json,
    extract::{Path, RawQuery, State, rejection::JsonRejection},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Sqlite, Transaction};
pub(crate) use tiers::read as read_tiers;

#[derive(Deserialize)]
pub(super) struct ProfileBatch {
    user_ids: Vec<Option<String>>,
}

pub(super) async fn batch_profiles(
    State(store): State<Store>,
    credential: AdminCredential,
    body: Body<ProfileBatch>,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    let mut tx = authorized(&store, &credential, false).await?;
    let input = body.map_err(|_| Error::BadUpdate)?.0.user_ids;
    if !(1..=500).contains(&input.len()) {
        return Err(Error::BadUpdate);
    }
    let mut ids = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in input {
        let id = user_id(raw.as_deref().unwrap_or_default())?;
        if seen.insert(id.clone()) {
            ids.push(id);
        }
    }
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).with_timezone(&zone);
    let data = profiles::read(&mut tx, &ids, now).await?;
    finish(tx, json!(data)).await
}

type Body<T> = std::result::Result<Json<T>, JsonRejection>;
type Tx = Transaction<'static, Sqlite>;
async fn authorized(store: &Store, credential: &AdminCredential, write: bool) -> Result<Tx> {
    let mut tx = if write {
        store.0.begin_with("BEGIN IMMEDIATE").await?
    } else {
        store.0.begin().await?
    };
    let actor = credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &actor).await? {
        return Err(Error::Compliance);
    }
    Ok(tx)
}
async fn finish(tx: Tx, data: Value) -> Result<Response> {
    tx.commit().await?;
    Ok(success(data))
}
fn rule_id(id: &str) -> Result<String> {
    uuid::Uuid::parse_str(id.trim())
        .map(|u| u.to_string())
        .map_err(|_| Error::InvalidLevelRule)
}

fn path_rule_id(raw: &str) -> Result<String> {
    rule_id(raw).map_err(|_| Error::Protected("", "Invalid level rule ID"))
}

#[derive(Deserialize)]
pub(super) struct CreateRule {
    #[serde(default, deserialize_with = "crate::proxies::null_default")]
    name: String,
    window_days: Option<i64>,
}
#[derive(Deserialize)]
pub(super) struct UpdateRule {
    name: Option<String>,
    window_days: Option<i64>,
    enabled: Option<bool>,
    tiers: Option<Vec<tiers::Input>>,
}
#[derive(Deserialize)]
pub(super) struct Assignment {
    rule_ids: Option<Vec<String>>,
}
#[derive(Deserialize)]
pub(super) struct BatchAssignment {
    user_ids: Vec<String>,
    rule_ids: Option<Vec<String>>,
    operation: String,
}

pub(super) async fn list_rules(
    State(s): State<Store>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, false).await?;
    let data = rules::list(&mut tx, None).await?;
    finish(tx, json!(data)).await
}
pub(super) async fn get_rule(
    State(s): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, false).await?;
    let data = rules::one(&mut tx, &path_rule_id(&id)?).await?;
    finish(tx, data).await
}
pub(super) async fn create_rule(
    State(s): State<Store>,
    credential: AdminCredential,
    body: Body<CreateRule>,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, true).await?;
    let data = rules::create(
        &mut tx,
        body.map_err(|_| Error::Protected("", "Invalid request: invalid level rule document"))?
            .0,
    )
    .await?;
    finish(tx, data).await
}
pub(super) async fn update_rule(
    State(s): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
    body: Body<UpdateRule>,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, true).await?;
    let data = rules::update(
        &mut tx,
        &path_rule_id(&id)?,
        body.map_err(|_| Error::Protected("", "Invalid request: invalid level rule document"))?
            .0,
    )
    .await?;
    finish(tx, data).await
}
pub(super) async fn delete_rule(
    State(s): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, true).await?;
    rules::delete(&mut tx, &path_rule_id(&id)?).await?;
    finish(tx, json!({"deleted":true})).await
}
pub(crate) async fn select_default_rule(
    db: &mut sqlx::SqliteConnection,
    id: &str,
) -> Result<String> {
    let id = rule_id(id)?;
    rules::make_default(db, &id).await?;
    Ok(id)
}

pub(super) async fn set_default_rule(
    State(s): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, true).await?;
    select_default_rule(&mut tx, &id).await?;
    finish(tx, json!({"is_default":true})).await
}
pub(super) async fn user_rules(
    State(s): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, false).await?;
    let id = user_id(&id)?;
    let data = rules::for_user(&mut tx, &id).await?;
    finish(tx, json!(data)).await
}
pub(super) async fn replace_user_rules(
    State(s): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
    body: Body<Assignment>,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, true).await?;
    let id = user_id(&id)?;
    let req = body
        .map_err(|_| Error::Protected("", "Invalid request: invalid assignment document"))?
        .0;
    let (_, target) = members::assign(
        &mut tx,
        std::slice::from_ref(&id),
        req.rule_ids.as_deref().unwrap_or_default(),
        "replace",
    )
    .await?;
    finish(tx, json!({"user_id":id,"rule_ids":[target]})).await
}
pub(super) async fn batch_assign_rules(
    State(s): State<Store>,
    credential: AdminCredential,
    body: Body<BatchAssignment>,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, true).await?;
    let req = body
        .map_err(|_| Error::Protected("", "Invalid request: invalid assignment document"))?
        .0;
    let (affected, _) = members::assign(
        &mut tx,
        &req.user_ids,
        req.rule_ids.as_deref().unwrap_or_default(),
        &req.operation,
    )
    .await?;
    finish(tx, json!({"affected":affected})).await
}
pub(super) async fn list_rule_members(
    State(s): State<Store>,
    Path(id): Path<String>,
    RawQuery(raw): RawQuery,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = authorized(&s, &credential, false).await?;
    let p = crate::usage_history::ListParams::parse(raw.as_deref().unwrap_or(""));
    let (page, size) = crate::usage_history::list_pagination(&p, 1000);
    let data = members::list(
        &mut tx,
        &path_rule_id(&id)?,
        p.raw("search").trim(),
        page,
        size,
    )
    .await?;
    finish(tx, data).await
}
