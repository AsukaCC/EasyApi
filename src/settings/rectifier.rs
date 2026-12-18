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
use sqlx::SqliteConnection;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Policy {
    pub(crate) enabled: bool,
    thinking_signature_enabled: bool,
    pub(crate) thinking_budget_enabled: bool,
    pub(crate) apikey_signature_enabled: bool,
    pub(crate) apikey_signature_patterns: Vec<String>,
}
impl Policy {
    fn decode(value: Value) -> Option<Self> {
        if value.is_null() {
            return Some(Self::default());
        }
        let Value::Object(mut fields) = value else {
            return None;
        };
        fields.retain(|_, v| !v.is_null());
        if let Some(Value::Array(patterns)) = fields.get_mut("apikey_signature_patterns") {
            for p in patterns.iter_mut().filter(|p| p.is_null()) {
                *p = Value::String(String::new())
            }
        }
        serde_json::from_value(Value::Object(fields)).ok()
    }
}
pub(crate) async fn load(db: &mut SqliteConnection) -> Result<Policy, sqlx::Error> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT rectifier_settings FROM panel_settings WHERE singleton=1")
            .fetch_one(db)
            .await?;
    Ok(raw
        .and_then(|v| serde_json::from_str(&v).ok())
        .and_then(Policy::decode)
        .unwrap_or_else(|| Policy {
            enabled: true,
            thinking_signature_enabled: true,
            thinking_budget_enabled: true,
            ..Policy::default()
        }))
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
    let Some(mut policy) = body.ok().and_then(|Json(v)| Policy::decode(v)) else {
        return Ok(bad("Invalid request: invalid rectifier settings"));
    };
    if policy.apikey_signature_patterns.len() > 50 {
        return Ok(bad("Too many signature patterns (max 50)"));
    }
    policy.apikey_signature_patterns = policy
        .apikey_signature_patterns
        .into_iter()
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
        .collect();
    if policy
        .apikey_signature_patterns
        .iter()
        .any(|p| p.len() > 500)
    {
        return Ok(bad("Signature pattern too long (max 500 characters)"));
    }
    save(
        &store,
        &claims,
        "UPDATE panel_settings SET rectifier_settings=? WHERE singleton=1",
        json!(policy),
    )
    .await
}
