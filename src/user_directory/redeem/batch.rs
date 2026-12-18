use super::{AdminCredential, Error, Result, Store, now, panel::write, success};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    response::Response,
};
use serde::{Deserialize, Deserializer};
use serde_json::json;
use std::collections::BTreeSet;

#[derive(Deserialize)]
pub(super) struct Batch {
    ids: Vec<String>,
    fields: Fields,
}

fn provided<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Ok(Some(Option::<T>::deserialize(d)?))
}
#[derive(Deserialize)]
struct Fields {
    status: Option<String>,
    notes: Option<String>,
    r#type: Option<String>,
    value: Option<f64>,
    #[serde(default, deserialize_with = "provided")]
    expires_at: Option<Option<chrono::DateTime<chrono::Utc>>>,
    #[serde(default, deserialize_with = "provided")]
    group_id: Option<Option<String>>,
}

pub(super) async fn update(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Json<Batch>, JsonRejection>,
) -> Result<Response> {
    let mut tx = write(&store, &actor).await?;
    let Json(batch) =
        body.map_err(|_| Error::Protected("", "Invalid request: invalid batch update"))?;
    let fields = batch.fields;
    if batch.ids.is_empty() {
        return Err(Error::Protected(
            "",
            "Invalid request: at least one redeem code ID is required",
        ));
    }
    if fields.r#type.is_some() || fields.value.is_some() {
        return Err(Error::Protected(
            "REDEEM_CODE_CORE_FIELDS_IMMUTABLE",
            "type and value cannot be batch updated",
        ));
    }
    let protected =
        fields.status.is_some() || fields.expires_at.is_some() || fields.group_id.is_some();
    if !protected && fields.notes.is_none() {
        return Err(Error::Protected(
            "REDEEM_CODE_BATCH_UPDATE_EMPTY",
            "at least one field must be selected",
        ));
    }
    let ids: BTreeSet<_> = batch.ids.into_iter().collect();
    if ids.iter().any(String::is_empty) {
        return Err(Error::Protected(
            "REDEEM_CODE_BATCH_UPDATE_INVALID_ID",
            "ids must be positive",
        ));
    }
    if fields
        .status
        .as_deref()
        .is_some_and(|s| !matches!(s, "unused" | "disabled"))
    {
        return Err(Error::Protected(
            "REDEEM_CODE_STATUS_INVALID",
            "status must be unused or disabled",
        ));
    }
    let expires = fields.expires_at.flatten().map(|t| t.timestamp_micros());
    if expires.is_some_and(|time| time <= now()) {
        return Err(Error::Protected(
            "REDEEM_CODE_EXPIRES_AT_INVALID",
            "expires_at must be in the future",
        ));
    }
    let group = fields.group_id.as_ref().and_then(Option::as_ref);
    if group.is_some_and(|g| g.trim().is_empty()) {
        return Err(Error::Protected(
            "REDEEM_CODE_GROUP_ID_INVALID",
            "group_id must be a UUID",
        ));
    }
    // Validate the same panel selection the caller sent, including its size.
    // Joining the array avoids exceeding SQLite's variable limit.
    let count = ids.len();
    let validated = ids
        .into_iter()
        .map(|v| uuid::Uuid::parse_str(&v).map(|id| id.to_string()))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| Error::RedeemStorage)?;
    let ids = json!(validated).to_string();
    let (found,used):(i64,i64)=sqlx::query_as("SELECT count(*), count(CASE WHEN status='used' THEN 1 END) FROM redeem_codes WHERE id IN (SELECT value FROM json_each(?))").bind(&ids).fetch_one(&mut *tx).await?;
    if found as usize != count {
        return Err(Error::RedeemMissing);
    }
    if protected && used > 0 {
        return Err(Error::RedeemUsed);
    }
    let group = group
        .map(|s| uuid::Uuid::parse_str(s).map(|id| id.to_string()))
        .transpose()
        .map_err(|_| Error::RedeemStorage)?;
    let affected=sqlx::query("UPDATE redeem_codes SET status=coalesce(?,status),notes=coalesce(?,notes),
        expires_us=CASE WHEN ? THEN ? ELSE expires_us END, group_id=CASE WHEN ? THEN ? ELSE group_id END
        WHERE id IN (SELECT value FROM json_each(?))")
        .bind(fields.status).bind(fields.notes).bind(fields.expires_at.is_some()).bind(expires)
        .bind(fields.group_id.is_some()).bind(group).bind(ids).execute(&mut *tx).await.map_err(|_|Error::RedeemStorage)?;
    if affected.rows_affected() != found as u64 {
        return Err(Error::RedeemMissing);
    }
    tx.commit().await?;
    Ok(success(
        json!({"updated":found,"message":"Redeem codes updated successfully"}),
    ))
}
