mod observations;

use super::{Error, FullAdmin, Result, account_id, crypto, dto::PrivateFields, record_change};
use crate::{Store, proxies};
use axum::{
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::StatusCode,
    response::Response,
};
use serde::{
    Deserializer,
    de::{IgnoredAny, MapAccess, Visitor},
};
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;

pub(super) const KEY: &str = "grok_media_eligible";
pub(super) fn normalize(
    platform: &str,
    extra: &mut Map<String, Value>,
) -> std::result::Result<(), &'static str> {
    if platform == "grok" {
        match extra.get(KEY) {
            Some(Value::Null) => {
                extra.remove(KEY);
            }
            Some(Value::Bool(_)) | None => {}
            _ => return Err("grok_media_eligible must be a boolean or null"),
        }
    }
    Ok(())
}
pub(super) fn invalid(message: &'static str) -> Error {
    Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "GROK_MEDIA_ELIGIBILITY_INVALID",
        message,
    )
}
pub(super) fn set_override(fields: &mut PrivateFields, enabled: Option<bool>) {
    if let Some(enabled) = enabled {
        fields
            .extra
            .get_or_insert_with(Map::new)
            .insert(KEY.into(), enabled.into());
    } else if let Some(extra) = &mut fields.extra {
        extra.remove(KEY);
    }
}

pub(super) fn eligibility(fields: &PrivateFields, oauth: bool) -> (bool, &'static str) {
    let manual = fields
        .extra
        .as_ref()
        .and_then(|m| m.get(KEY))
        .and_then(Value::as_bool);
    match manual {
        Some(true) => (true, "override_enabled"),
        Some(false) => (false, "override_disabled"),
        None if !oauth => (true, "non_oauth"),
        None => observations::decision(fields),
    }
}

fn response(id: &str, fields: &PrivateFields) -> Response {
    let (eligible, reason) = eligibility(fields, true);
    let mode = match reason {
        "override_enabled" => "enabled",
        "override_disabled" => "disabled",
        _ => "auto",
    };
    proxies::success(json!({"account_id":id,"mode":mode,"eligible":eligible,"reason":reason}))
}
fn parse_id(raw: &str) -> Result<String> {
    account_id(raw).map_err(|_| {
        Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "INVALID_ACCOUNT_ID",
            "Invalid account ID",
        )
    })
}
async fn load(db: &mut SqliteConnection, store: &Store, id: &str) -> Result<PrivateFields> {
    let (platform,kind,envelope):(String,String,Vec<u8>)=sqlx::query_as("SELECT a.platform,a.account_type,d.envelope FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL").bind(id).fetch_optional(db).await?.ok_or(Error::AccountNotFound)?;
    if platform != "grok" || kind != "oauth" {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "GROK_MEDIA_ELIGIBILITY_UNSUPPORTED_ACCOUNT",
            "media eligibility is only supported for Grok OAuth accounts",
        ));
    }
    crypto::open(&store.1, id, &envelope)
}
pub(super) async fn get(
    State(store): State<Store>,
    admin: FullAdmin,
    Path(raw): Path<String>,
) -> Result<Response> {
    let id = parse_id(&raw)?;
    let mut tx = store.0.begin().await?;
    admin.owner(&mut tx).await?;
    let fields = load(&mut tx, &store, &id).await?;
    tx.commit().await?;
    Ok(response(&id, &fields))
}
pub(super) async fn put(
    State(store): State<Store>,
    admin: FullAdmin,
    Path(raw): Path<String>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let id = parse_id(&raw)?;
    let body = proxies::body_bytes(body)?;
    save(&store, &admin, &id, &body).await
}
struct ModeField;

impl<'de> Visitor<'de> for ModeField {
    type Value = String;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a Grok media eligibility request")
    }

    fn visit_unit<E>(self) -> std::result::Result<String, E> {
        Ok(String::new())
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<String, M::Error> {
        let mut mode = String::new();
        while let Some(field) = map.next_key::<String>()? {
            if field.eq_ignore_ascii_case("mode") {
                if let Some(value) = map.next_value::<Option<String>>()? {
                    mode = value;
                }
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(mode)
    }
}

fn parse_mode(body: &[u8]) -> Result<Option<bool>> {
    let mut input = serde_json::Deserializer::from_slice(body);
    let mode = input
        .deserialize_any(ModeField)
        .map_err(|_| Error::Bad("Invalid request"))?;
    match mode.as_str() {
        "" => Err(Error::Bad(
            "Invalid request: Key: 'updateGrokMediaEligibilityRequest.Mode' Error:Field validation for 'Mode' failed on the 'required' tag",
        )),
        "auto" => Ok(None),
        "enabled" => Ok(Some(true)),
        "disabled" => Ok(Some(false)),
        _ => Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "GROK_MEDIA_ELIGIBILITY_INVALID_MODE",
            "mode must be one of auto, enabled, disabled",
        )),
    }
}

async fn save(store: &Store, admin: &FullAdmin, id: &str, body: &[u8]) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    admin.authorize_write(&mut tx).await?;
    let mut fields = load(&mut tx, store, id).await?;
    let enabled = parse_mode(body)?;
    set_override(&mut fields, enabled);
    sqlx::query("UPDATE upstream_account_data SET envelope=?, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?").bind(crypto::seal(&store.1,id,&fields)?).bind(id).execute(&mut *tx).await?;
    record_change(&mut tx, id).await?;
    let saved = load(&mut tx, store, id).await?;
    tx.commit().await?;
    Ok(response(id, &saved))
}
