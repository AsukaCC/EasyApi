use super::{Amount, Error, Row, Store, find};
use crate::auth::scoped::{KeyCredential, ScopedPermission, active_creator};
use crate::decimal::Decimal;
use axum::{
    Extension, Json,
    extract::{Path, State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sqlx::{Sqlite, Transaction};
use uuid::Uuid;

#[derive(Deserialize)]
pub(super) struct Input {
    code: Option<String>,
    bonus_amount: Option<Number>,
    bonus_validity_days: Option<i64>,
    max_uses: Option<i64>,
    status: Option<String>,
    expires_at: Option<i64>,
    notes: Option<String>,
}
type Body = Result<Json<Input>, JsonRejection>;

async fn transaction(
    store: &Store,
    h: &HeaderMap,
    key: Option<Extension<KeyCredential>>,
    permission: ScopedPermission,
) -> Result<Transaction<'static, Sqlite>, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = if let Some(Extension(key)) = key {
        let (owner, policy) = key.verify(&mut tx).await.map_err(Error::Auth)?;
        if !active_creator(&mut tx, &owner).await.map_err(Error::Auth)? {
            return Err(Error::Auth(crate::auth::Error::InvalidAdminKey));
        }
        permission.authorize(&policy).map_err(Error::Auth)?;
        owner
    } else {
        let claims = store.admin_claims(h).map_err(Error::Auth)?;
        Store::admin_on(&mut tx, &claims)
            .await
            .map_err(Error::Auth)?
            .id
    };
    if !crate::admin_compliance::accepted_on(&mut tx, &owner).await? {
        return Err(Error::Compliance);
    }
    Ok(tx)
}

fn id(raw: &str) -> Result<String, Error> {
    Uuid::parse_str(raw.trim())
        .map(|id| id.to_string())
        .map_err(|_| Error::InvalidId)
}
fn amount(n: &Number, create: bool) -> Result<Amount, Error> {
    let decimal = Decimal::magnitude(n).ok_or(Error::InvalidRequest)?;
    if !decimal.digits.is_empty() && n.as_str().starts_with('-')
        || create && decimal.digits.is_empty()
    {
        return Err(Error::InvalidRequest);
    }
    decimal
        .units(8)
        .and_then(Amount::from_units)
        .ok_or(Error::InvalidRequest)
}
fn normalize_code(raw: &str) -> Result<String, Error> {
    let code = raw.trim().to_uppercase();
    if code.is_empty() || code.len() > 32 || code.contains('\0') {
        return Err(Error::Persist);
    }
    Ok(code)
}
fn micros(seconds: i64) -> Result<i64, Error> {
    seconds.checked_mul(1_000_000).ok_or(Error::InvalidRequest)
}
impl Input {
    fn parse(body: Body) -> Result<Self, Error> {
        let input = body.map_err(|_| Error::InvalidRequest)?.0;
        if input.max_uses.is_some_and(|n| n < 0) {
            return Err(Error::InvalidRequest);
        }
        Ok(input)
    }
}

pub(super) async fn create(
    State(store): State<Store>,
    headers: HeaderMap,
    key: Option<Extension<KeyCredential>>,
    body: Body,
) -> Result<Json<Value>, Error> {
    let mut tx = transaction(&store, &headers, key, ScopedPermission::PromoWrite).await?;
    let input = Input::parse(body)?;
    let bonus = amount(
        input.bonus_amount.as_ref().ok_or(Error::InvalidRequest)?,
        true,
    )?;
    let days = match input.bonus_validity_days.unwrap_or_default() {
        0 => crate::settings::bonus_validity_days(&mut tx).await?,
        v @ 1..=3650 => v,
        _ => return Err(Error::InvalidRequest),
    };
    let code = match input.code.as_deref().map(str::trim).unwrap_or_default() {
        "" => {
            let mut bytes = [0; 8];
            getrandom::fill(&mut bytes).map_err(|_| Error::Store)?;
            hex::encode_upper(bytes)
        }
        raw => normalize_code(raw)?,
    };
    let id = Uuid::now_v7().to_string();
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let row:Row=sqlx::query_as("INSERT INTO promo_codes(id,code,bonus_amount,bonus_validity_days,max_uses,used_count,status,expires_us,notes,created_us,updated_us)
        VALUES(?,?,?,?,?,0,'active',?,?,?,?) RETURNING *").bind(id).bind(code).bind(bonus.text()).bind(days).bind(input.max_uses.unwrap_or_default())
        .bind(input.expires_at.map(micros).transpose()?).bind(input.notes.unwrap_or_default()).bind(now).bind(now).fetch_one(&mut *tx).await.map_err(|_|Error::Persist)?;
    let response = row.response()?;
    tx.commit().await?;
    Ok(super::super::success(response))
}

pub(super) async fn update(
    State(store): State<Store>,
    headers: HeaderMap,
    key: Option<Extension<KeyCredential>>,
    Path(raw): Path<String>,
    body: Body,
) -> Result<Json<Value>, Error> {
    let mut tx = transaction(&store, &headers, key, ScopedPermission::PromoWrite).await?;
    let id = id(&raw)?;
    let input = Input::parse(body)?;
    if input
        .status
        .as_deref()
        .is_some_and(|s| !matches!(s, "active" | "disabled"))
        || input
            .bonus_validity_days
            .is_some_and(|v| !(1..=3650).contains(&v))
    {
        return Err(Error::InvalidRequest);
    }
    let old = find(&mut tx, &id).await?;
    let code = input
        .code
        .as_deref()
        .map(normalize_code)
        .transpose()?
        .unwrap_or(old.code);
    let bonus = input
        .bonus_amount
        .as_ref()
        .map(|n| amount(n, false).map(Amount::text))
        .transpose()?
        .unwrap_or(old.bonus_amount);
    let expires = match input.expires_at {
        None => old.expires_us,
        Some(0) => None,
        Some(s) => Some(micros(s)?),
    };
    let row:Row=sqlx::query_as("UPDATE promo_codes SET code=?,bonus_amount=?,bonus_validity_days=?,max_uses=?,status=?,expires_us=?,notes=? WHERE id=? RETURNING *")
        .bind(code).bind(bonus).bind(input.bonus_validity_days.unwrap_or(old.bonus_validity_days)).bind(input.max_uses.unwrap_or(old.max_uses))
        .bind(input.status.unwrap_or(old.status)).bind(expires).bind(input.notes.or(old.notes).unwrap_or_default()).bind(id).fetch_one(&mut *tx).await.map_err(|_|Error::Persist)?;
    let response = row.response()?;
    tx.commit().await?;
    Ok(super::super::success(response))
}
pub(super) async fn remove(
    State(store): State<Store>,
    headers: HeaderMap,
    key: Option<Extension<KeyCredential>>,
    Path(raw): Path<String>,
) -> Result<Json<Value>, Error> {
    let mut tx = transaction(&store, &headers, key, ScopedPermission::PromoDelete).await?;
    sqlx::query("DELETE FROM promo_codes WHERE id=?")
        .bind(id(&raw)?)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(super::super::success(
        json!({"message":"Promo code deleted successfully"}),
    ))
}
