use super::{Error, Result, account_rate_number, success};
use crate::{
    Store,
    auth::scoped::{AdminCredential, KeyCredential, ScopedPermission},
};
use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

pub(super) fn router() -> Router<Store> {
    Router::new()
        .route(
            "/api/v1/admin/groups/{id}/rate-multipliers",
            get(read).put(retired_update).delete(retired_clear),
        )
        .route(
            "/api/v1/admin/groups/{id}/rpm-overrides",
            put(update).delete(clear),
        )
}

fn group_id(raw: &str) -> Result<String> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|id| id.to_string())
        .map_err(|_| Error::BadId)
}

async fn authorize_retired(
    store: &Store,
    credential: &AdminCredential,
    id: &str,
) -> axum::response::Result<()> {
    let mut db = store.0.acquire().await.map_err(Error::from)?;
    credential
        .actor_on(&mut db, ScopedPermission::FullAccess)
        .await?;
    group_id(id)?;
    Ok(())
}

async fn retired_clear(
    State(store): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> axum::response::Result<Response> {
    authorize_retired(&store, &credential, &id).await?;
    Err(crate::user_directory::Error::DeprecatedRates.into())
}

async fn retired_update(
    State(store): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
    bytes: axum::body::Bytes,
) -> axum::response::Result<Response> {
    authorize_retired(&store, &credential, &id).await?;
    let mut parser = serde_json::Deserializer::from_slice(&bytes);
    let payload = Value::deserialize(&mut parser).map_err(|err| {
        Error::BadUpdate(if bytes.iter().all(u8::is_ascii_whitespace) {
            "Invalid request: EOF"
        } else if err.is_eof() {
            "Invalid request: unexpected EOF"
        } else {
            "Invalid request: invalid JSON"
        })
    })?;
    validate_retired_batch(&payload).map_err(|message| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"code":400,"message":message})),
        )
    })?;
    Err(crate::user_directory::Error::DeprecatedRates.into())
}

fn validate_retired_batch(payload: &Value) -> std::result::Result<(), String> {
    let error = |value: &Value, target: &str| {
        let kind = match value {
            Value::Array(_) => "array",
            Value::Object(_) => "object",
            Value::String(_) => "string",
            Value::Number(_) => "number",
            Value::Bool(_) => "bool",
            Value::Null => "null",
        };
        format!("Invalid request: json: cannot unmarshal {kind} into Go {target}")
    };
    let required = "Invalid request: Key: 'BatchSetGroupRateMultipliersRequest.Entries' Error:Field validation for 'Entries' failed on the 'required' tag";
    if payload.is_null() {
        return Err(required.into());
    }
    let fields = payload.as_object().ok_or_else(|| {
        error(
            payload,
            "value of type admin.BatchSetGroupRateMultipliersRequest",
        )
    })?;
    let entries = fields
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("entries"))
        .map(|(_, v)| v)
        .filter(|v| !v.is_null())
        .ok_or(required)?;
    let array_type = "struct field BatchSetGroupRateMultipliersRequest.entries of type []service.GroupRateMultiplierInput";
    let entry_type = "struct field BatchSetGroupRateMultipliersRequest.entries of type service.GroupRateMultiplierInput";
    for entry in entries
        .as_array()
        .ok_or_else(|| error(entries, array_type))?
    {
        if entry.is_null() {
            continue;
        }
        for (key, value) in entry.as_object().ok_or_else(|| error(entry, entry_type))? {
            if value.is_null() {
                continue;
            }
            if key.eq_ignore_ascii_case("user_id") && !value.is_string() {
                return Err(error(
                    value,
                    "struct field GroupRateMultiplierInput.entries.user_id of type string",
                ));
            }
            if key.eq_ignore_ascii_case("rate_multiplier")
                && !value.as_f64().is_some_and(f64::is_finite)
            {
                return Err(error(
                    value,
                    "struct field GroupRateMultiplierInput.entries.rate_multiplier of type float64",
                ));
            }
        }
    }
    Ok(())
}

async fn check_source(db: &mut SqliteConnection) -> Result<()> {
    let ready: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM installation i LEFT JOIN legacy_group_override_manifest m USING(singleton)
         WHERE (i.native_dispatch=1 AND m.source_id IS NULL) OR (i.native_dispatch=0 AND m.source_id IS NOT NULL))",
    ).fetch_one(db).await?;
    if !ready {
        return Err(Error::Data);
    }
    Ok(())
}

async fn read(
    State(store): State<Store>,
    Path(id): Path<String>,
    key: Option<axum::Extension<KeyCredential>>,
    h: HeaderMap,
) -> axum::response::Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    super::admin::group_reader(&mut tx, &store, &h, key, ScopedPermission::GroupConfigRead).await?;
    let id = group_id(&id)?;
    check_source(&mut tx).await?;
    let entries = entries(&mut tx, &id).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(success(Value::Array(entries)))
}

async fn entries(db: &mut SqliteConnection, group: &str) -> Result<Vec<Value>> {
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            Option<String>,
            String,
            Option<i64>,
            Option<i64>,
        ),
    >(
        "SELECT u.id,u.username,u.email,p.notes,u.status,o.rate_units,o.rpm_override
         FROM user_group_overrides o JOIN users u ON u.id=o.user_id AND u.deleted_at IS NULL
         LEFT JOIN user_directory_profiles p ON p.user_id=u.id WHERE o.group_id=? ORDER BY u.id",
    )
    .bind(group)
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|(id, name, email, notes, status, rate, rpm)| {
            let mut item = json!({"user_id":id,"user_name":name,"user_email":email,
            "user_notes":notes.ok_or(Error::Data)?,"user_status":status});
            if let Some(rate) = rate {
                item["rate_multiplier"] = json!(account_rate_number(rate));
            }
            if let Some(rpm) = rpm {
                item["rpm_override"] = json!(rpm);
            }
            Ok(item)
        })
        .collect()
}

#[derive(Deserialize)]
struct Batch {
    entries: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    user_id: String,
    rpm_override: Option<i64>,
}
type Body = std::result::Result<Json<Batch>, JsonRejection>;

async fn update(
    State(store): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
    body: Body,
) -> axum::response::Result<Response> {
    write(store, id, credential, Some(body)).await
}

async fn clear(
    State(store): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> axum::response::Result<Response> {
    write(store, id, credential, None).await
}

async fn write(
    store: Store,
    id: String,
    credential: AdminCredential,
    body: Option<Body>,
) -> axum::response::Result<Response> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let id = group_id(&id)?;
    let mut values = BTreeMap::new();
    let mut message = "RPM overrides cleared successfully";
    if let Some(body) = body {
        let batch = body
            .map_err(|_| Error::BadUpdate("Invalid request: expected RPM override entries"))?
            .0;
        let mut raw = BTreeMap::new();
        for entry in batch.entries {
            if entry.rpm_override.is_some_and(|v| v < 0) {
                return Ok((
                    StatusCode::BAD_REQUEST,
                    Json(json!({"code":400,"reason":"INVALID_RPM_OVERRIDE",
                    "message":format!("rpm_override must be >= 0 (user_id={})",entry.user_id)})),
                )
                    .into_response());
            }
            raw.insert(entry.user_id, entry.rpm_override);
        }
        // The source repository deduplicates literal IDs first, clears NULL entries, then
        // upserts non-NULL entries in one statement. Two upserts to one UUID fail.
        for (raw_id, rpm) in raw {
            let user = super::storage_uuid(&raw_id).ok_or(Error::UpdateService)?;
            if let Some(rpm) = rpm {
                let rpm = i32::try_from(rpm).map_err(|_| Error::UpdateService)?;
                if values.insert(user, rpm).is_some() {
                    return Err(Error::UpdateService.into());
                }
            }
        }
        message = "RPM overrides updated successfully";
    }
    check_source(&mut tx).await?;
    replace(&mut tx, &id, values).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(success(json!({"message":message})))
}

async fn replace(
    db: &mut SqliteConnection,
    group: &str,
    values: BTreeMap<String, i32>,
) -> Result<()> {
    sqlx::query("DELETE FROM user_group_overrides WHERE group_id=? AND rate_units IS NULL")
        .bind(group)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE user_group_overrides SET rpm_override=NULL WHERE group_id=? AND rpm_override IS NOT NULL")
        .bind(group).execute(&mut *db).await?;
    if !values.is_empty() {
        sqlx::query(
            "INSERT INTO user_group_overrides(user_id,group_id,rpm_override)
             SELECT key,?,value FROM json_each(?) WHERE true
             ON CONFLICT(user_id,group_id) DO UPDATE SET rpm_override=excluded.rpm_override",
        )
        .bind(group)
        .bind(serde_json::to_string(&values)?)
        .execute(db)
        .await
        .map_err(|_| Error::UpdateService)?;
    }
    Ok(())
}
