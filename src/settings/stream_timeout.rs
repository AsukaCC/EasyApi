use super::cooldown::{bad, save};
use crate::{
    Store,
    auth::{Admin, Error},
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub enabled: bool,
    pub action: String,
    pub temp_unsched_minutes: i64,
    pub threshold_count: i64,
    pub threshold_window_minutes: i64,
}

impl Settings {
    fn decode(value: Value) -> Option<Self> {
        if value.is_null() {
            return Some(Self::default());
        }
        let Value::Object(mut obj) = value else {
            return None;
        };
        obj.retain(|_, v| !v.is_null());
        serde_json::from_value(Value::Object(obj)).ok()
    }
    fn built_in() -> Self {
        Self {
            enabled: false,
            action: "temp_unsched".into(),
            temp_unsched_minutes: 5,
            threshold_count: 3,
            threshold_window_minutes: 10,
        }
    }
    fn valid_action(&self) -> bool {
        matches!(self.action.as_str(), "temp_unsched" | "error" | "none")
    }
    fn normalized(mut self) -> Self {
        self.temp_unsched_minutes = self.temp_unsched_minutes.clamp(1, 60);
        self.threshold_count = self.threshold_count.clamp(1, 10);
        self.threshold_window_minutes = self.threshold_window_minutes.clamp(1, 60);
        if !self.valid_action() {
            self.action = "temp_unsched".into();
        }
        self
    }
    fn validate(&self) -> Result<(), String> {
        if !(1..=60).contains(&self.temp_unsched_minutes) {
            return Err("temp_unsched_minutes must be between 1-60".into());
        }
        if !(1..=10).contains(&self.threshold_count) {
            return Err("threshold_count must be between 1-10".into());
        }
        if !(1..=60).contains(&self.threshold_window_minutes) {
            return Err("threshold_window_minutes must be between 1-60".into());
        }
        if !self.valid_action() {
            return Err(format!("invalid action: {}", self.action));
        }
        Ok(())
    }
}

pub(crate) async fn load(db: &mut sqlx::SqliteConnection) -> Result<Settings, sqlx::Error> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT stream_timeout_settings FROM panel_settings WHERE singleton=1")
            .fetch_one(db)
            .await?;
    Ok(raw
        .and_then(|v| serde_json::from_str(&v).ok())
        .and_then(Settings::decode)
        .map(Settings::normalized)
        .unwrap_or_else(Settings::built_in))
}
pub(super) async fn read(State(store): State<Store>, _: Admin) -> Result<Json<Value>, Error> {
    let mut db = store.0.acquire().await?;
    Ok(super::ok(load(&mut db).await?))
}
pub(super) async fn update(
    State(store): State<Store>,
    headers: HeaderMap,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Error> {
    let claims = store.admin_claims(&headers)?;
    let Some(settings) = body.ok().and_then(|Json(v)| Settings::decode(v)) else {
        return Ok(bad("Invalid request: invalid stream timeout settings"));
    };
    if let Err(message) = settings.validate() {
        return Ok(bad(&message));
    }
    save(
        &store,
        &claims,
        "UPDATE panel_settings SET stream_timeout_settings=? WHERE singleton=1",
        json!(settings),
    )
    .await
}
