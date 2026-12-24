use super::{Error, Store, success};
use crate::wallet::Amount;
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(crate) fn fold_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

#[derive(Deserialize)]
pub(super) struct Request {
    code: String,
}

#[derive(sqlx::FromRow)]
struct Promo {
    id: String,
    notes: Option<String>,
    bonus_amount: String,
    max_uses: i64,
    used_count: i64,
    status: String,
    expires_us: Option<i64>,
}

fn invalid(reason: &str) -> Value {
    json!({"valid":false,"error_code":reason})
}

async fn preview(db: &mut SqliteConnection, code: &str) -> Result<Value, Error> {
    let promo = match usable(db, code).await? {
        Ok(promo) => promo,
        Err(reason) => return Ok(invalid(reason)),
    };
    let amount = Amount::from_decimal_text(&promo.bonus_amount).ok_or(Error::Unavailable)?;
    let mut data = json!({"valid":true});
    if amount != Amount::default() {
        data["bonus_amount"] = Value::Number(amount.number());
    }
    Ok(data)
}

async fn usable(
    db: &mut SqliteConnection,
    code: &str,
) -> Result<Result<Promo, &'static str>, Error> {
    let code = code.trim();
    if code.is_empty() {
        return Ok(Err("PROMO_CODE_INVALID"));
    }
    // SQLite's built-in NOCASE covers ASCII. Only the non-ASCII subset needs Unicode folding.
    let rows: Vec<Promo> = sqlx::query_as(
        "SELECT id,notes,bonus_amount,max_uses,used_count,status,expires_us FROM promo_codes
        WHERE code=?1 COLLATE NOCASE AND length(code)=length(CAST(code AS BLOB))
        UNION ALL SELECT id,notes,bonus_amount,max_uses,used_count,status,expires_us FROM promo_codes
        WHERE length(code)<>length(CAST(code AS BLOB)) AND code=?1 COLLATE promo_fold LIMIT 2",
    )
    .bind(code.to_lowercase())
    .fetch_all(db)
    .await?;
    let mut rows = rows.into_iter();
    let Some(promo) = rows.next() else {
        return Ok(Err("PROMO_CODE_NOT_FOUND"));
    };
    if rows.next().is_some() {
        return Ok(Err("PROMO_CODE_INVALID"));
    }
    if promo.expires_us.is_some_and(|t| {
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros() > t
    }) {
        return Ok(Err("PROMO_CODE_EXPIRED"));
    }
    if promo.status == "disabled" {
        return Ok(Err("PROMO_CODE_DISABLED"));
    }
    if promo.max_uses > 0 && promo.used_count >= promo.max_uses {
        return Ok(Err("PROMO_CODE_MAX_USED"));
    }
    if promo.status != "active" {
        return Ok(Err("PROMO_CODE_INVALID"));
    }
    Ok(Ok(promo))
}

pub(super) async fn validate(
    State(store): State<Store>,
    body: Result<Json<Request>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let mut tx = store.0.begin().await?;
    let (backend, disabled):(bool,bool)=sqlx::query_as("SELECT backend_mode_enabled,EXISTS(SELECT 1 FROM registration_settings WHERE name='promo_code_enabled' AND value='false') FROM panel_settings WHERE singleton=1").fetch_one(&mut *tx).await?;
    if backend {
        return Err(Error::BackendRegistration);
    }
    if disabled {
        return Ok(success(invalid("PROMO_CODE_DISABLED")));
    }
    let input = body.map_err(|_| Error::BadInput)?.0;
    if input.code.is_empty() {
        return Err(Error::BadInput);
    }
    let data = preview(&mut tx, &input.code).await?;
    Ok(success(data))
}
pub(crate) mod admin;
mod apply;
pub(super) use apply::redeem;
