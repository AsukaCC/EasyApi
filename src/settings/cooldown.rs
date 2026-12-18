use crate::{
    Store,
    auth::{Admin, Error},
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(Default, Deserialize)]
pub(super) struct Input {
    enabled: Option<bool>,
    cooldown_seconds: Option<i64>,
}

#[derive(Serialize)]
pub(crate) struct Settings {
    pub enabled: bool,
    pub cooldown_seconds: i64,
}

#[derive(Default, Deserialize)]
pub(super) struct OverloadInput {
    enabled: Option<bool>,
    cooldown_minutes: Option<i64>,
}

#[derive(Serialize)]
pub(crate) struct Overload {
    pub enabled: bool,
    pub cooldown_minutes: i64,
}

#[derive(Deserialize)]
pub(super) struct ImageToolCooldown {
    cooldown_minutes: Option<i64>,
}

impl ImageToolCooldown {
    fn minutes(&self) -> Option<i64> {
        self.cooldown_minutes.filter(|n| (1..=120).contains(n))
    }
}

pub(super) async fn read_image_tool(
    State(store): State<Store>,
    _: Admin,
) -> Result<Json<Value>, Error> {
    let minutes = image_tool_minutes(&mut *store.0.acquire().await?).await?;
    Ok(super::ok(json!({"cooldown_minutes":minutes})))
}

pub(crate) async fn image_tool_minutes(db: &mut SqliteConnection) -> Result<i64, sqlx::Error> {
    let raw: Option<String> = sqlx::query_scalar("SELECT openai_images_oauth_unavailable_cooldown_settings FROM panel_settings WHERE singleton=1")
        .fetch_one(db).await?;
    Ok(raw
        .as_deref()
        .and_then(|s| serde_json::from_str::<ImageToolCooldown>(s).ok())
        .and_then(|cfg| cfg.minutes())
        .unwrap_or(30))
}

pub(super) async fn update_image_tool(
    State(store): State<Store>,
    headers: HeaderMap,
    body: Result<Json<Option<ImageToolCooldown>>, JsonRejection>,
) -> Result<Response, Error> {
    let claims = store.admin_claims(&headers)?;
    let Ok(Json(input)) = body else {
        return Ok(bad("Invalid request: invalid image tool cooldown settings"));
    };
    let Some(minutes) = input.and_then(|cfg| cfg.minutes()) else {
        return Ok(bad("cooldown_minutes must be between 1-120"));
    };
    save(&store, &claims, "UPDATE panel_settings SET openai_images_oauth_unavailable_cooldown_settings=? WHERE singleton=1",json!({"cooldown_minutes":minutes})).await
}

pub(crate) async fn overload(db: &mut SqliteConnection) -> Result<Overload, sqlx::Error> {
    let raw: Option<String> = sqlx::query_scalar(
        "SELECT overload_cooldown_settings FROM panel_settings WHERE singleton=1",
    )
    .fetch_one(db)
    .await?;
    let input = raw
        .as_deref()
        .and_then(|s| serde_json::from_str::<Option<OverloadInput>>(s).ok())
        .map(Option::unwrap_or_default);
    Ok(match input {
        Some(input) => Overload {
            enabled: input.enabled.unwrap_or(false),
            cooldown_minutes: input.cooldown_minutes.unwrap_or(0).clamp(1, 120),
        },
        None => Overload {
            enabled: true,
            cooldown_minutes: 10,
        },
    })
}

pub(super) async fn read_overload(
    State(store): State<Store>,
    _: Admin,
) -> Result<Json<Value>, Error> {
    let mut db = store.0.acquire().await?;
    Ok(super::ok(overload(&mut db).await?))
}

pub(super) fn bad(message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"code":400,"message":message})),
    )
        .into_response()
}

pub(super) async fn update_overload(
    State(store): State<Store>,
    headers: HeaderMap,
    body: Result<Json<Option<OverloadInput>>, JsonRejection>,
) -> Result<Response, Error> {
    let claims = store.admin_claims(&headers)?;
    let Ok(Json(input)) = body else {
        return Ok(bad("Invalid request: invalid overload cooldown settings"));
    };
    let input = input.unwrap_or_default();
    let enabled = input.enabled.unwrap_or(false);
    let mut minutes = input.cooldown_minutes.unwrap_or(0);
    if !(1..=120).contains(&minutes) {
        if enabled {
            return Ok(bad("cooldown_minutes must be between 1-120"));
        }
        minutes = 10;
    }
    save(
        &store,
        &claims,
        "UPDATE panel_settings SET overload_cooldown_settings=? WHERE singleton=1",
        json!(Overload {
            enabled,
            cooldown_minutes: minutes
        }),
    )
    .await
}

pub(crate) async fn effective(db: &mut SqliteConnection) -> Result<Settings, sqlx::Error> {
    let raw: Option<String> = sqlx::query_scalar(
        "SELECT rate_limit_429_cooldown_settings FROM panel_settings WHERE singleton=1",
    )
    .fetch_one(db)
    .await?;
    let input = raw
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Option<Input>>(raw).ok())
        .map(Option::unwrap_or_default);
    Ok(match input {
        Some(input) => Settings {
            enabled: input.enabled.unwrap_or(false),
            cooldown_seconds: input.cooldown_seconds.unwrap_or(0).clamp(1, 7200),
        },
        None => Settings {
            enabled: true,
            cooldown_seconds: 5,
        },
    })
}

pub(super) async fn read(State(store): State<Store>, _: Admin) -> Result<Json<Value>, Error> {
    let mut db = store.0.acquire().await?;
    Ok(super::ok(effective(&mut db).await?))
}

pub(super) async fn update(
    State(store): State<Store>,
    headers: HeaderMap,
    body: Result<Json<Option<Input>>, JsonRejection>,
) -> Result<Response, Error> {
    let claims = store.admin_claims(&headers)?;
    let Ok(Json(input)) = body else {
        return Ok(bad("Invalid request: invalid 429 cooldown settings"));
    };
    let input = input.unwrap_or_default();
    let enabled = input.enabled.unwrap_or(false);
    let mut seconds = input.cooldown_seconds.unwrap_or(0);
    if !(1..=7200).contains(&seconds) {
        if enabled {
            return Ok(bad("cooldown_seconds must be between 1-7200"));
        }
        seconds = 5;
    }
    let cfg = Settings {
        enabled,
        cooldown_seconds: seconds,
    };
    save(
        &store,
        &claims,
        "UPDATE panel_settings SET rate_limit_429_cooldown_settings=? WHERE singleton=1",
        json!(cfg),
    )
    .await
}

pub(super) async fn save(
    store: &Store,
    claims: &crate::auth::AdminProof,
    update: &'static str,
    cfg: Value,
) -> Result<Response, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = Store::admin_on(&mut tx, claims).await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &actor.id).await? {
        return Ok(crate::admin_compliance::locked());
    }
    sqlx::query(update)
        .bind(cfg.to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(super::ok(cfg).into_response())
}
