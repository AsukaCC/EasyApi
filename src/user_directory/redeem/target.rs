use super::{AdminCredential, Error, Result, Row, Store, consume, generate, json, now, success};
use crate::proxies;
use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde::Deserialize;
use serde_json::{Number, Value};
use sqlx::SqliteConnection;

#[derive(Deserialize)]
pub(super) struct Input {
    code: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    value: Number,
    user_id: String,
    group_id: Option<String>,
    validity_days: Option<i32>,
    bonus_validity_days: Option<i32>,
    notes: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    expires_in_days: Option<i32>,
}
const INVALID: Error =
    Error::Protected("", "Invalid request: invalid create-and-redeem parameters");
impl Input {
    async fn redeem(
        &self,
        db: &mut SqliteConnection,
        locks: &consume::Locks,
        value: crate::wallet::Amount,
        expiry: Option<i64>,
        zone: Tz,
    ) -> Result<Value> {
        let prior = sqlx::query_as::<_, Row>("SELECT * FROM redeem_codes WHERE code=?")
            .bind(&self.code)
            .fetch_optional(&mut *db)
            .await?;
        if let Some(row) = prior {
            if row.status == "expired"
                || row.status == "unused" && row.expires_us.is_some_and(|e| e <= now())
            {
                return Err(Error::RedeemFailure(
                    StatusCode::CONFLICT,
                    "REDEEM_CODE_EXPIRED",
                    "redeem code expired".into(),
                ));
            }
            if row.status != "unused" || row.used_us.is_some() || row.used_by.is_some() {
                return if row.used_by.as_ref() == Some(&self.user_id) {
                    Ok(json!({"redeem_code":row.admin_value(now())?}))
                } else {
                    Err(Error::RedeemFailure(
                        StatusCode::CONFLICT,
                        "REDEEM_CODE_CONFLICT",
                        "redeem code already used by another user".into(),
                    ))
                };
            }
        } else {
            // The old creator stores the fixed voucher before attempting the grant.
            if self.code.is_empty() || self.code.len() > 32 {
                return Err(Error::RedeemStorage);
            }
            let group = self
                .group_id
                .as_deref()
                .map(uuid::Uuid::parse_str)
                .transpose()
                .map_err(|_| Error::RedeemStorage)?
                .map(|id| id.to_string());
            sqlx::query("INSERT INTO redeem_codes(id,code,type,value,status,notes,created_us,expires_us,group_id,validity_days,bonus_validity_days) VALUES(?,?,?,?,'unused',?,?,?,?,?,?)")
                .bind(uuid::Uuid::now_v7().to_string()).bind(&self.code).bind(&self.kind).bind(value.text()).bind(self.notes.as_deref().unwrap_or("")).bind(now()).bind(expiry).bind(group)
                .bind(self.validity_days.unwrap_or(0)).bind(self.bonus_validity_days.unwrap_or(0)).execute(&mut *db).await.map_err(|_|Error::RedeemStorage)?;
        }
        let _guard = locks.acquire(&self.code)?;
        let row = consume::attempt(db, &self.user_id, &self.code, zone).await?;
        Ok(json!({"redeem_code":row.admin_value(now())?}))
    }
}

pub(super) async fn handler(
    State(store): State<Store>,
    actor: AdminCredential,
    headers: HeaderMap,
    Extension(locks): Extension<consume::Locks>,
    body: std::result::Result<Json<Input>, JsonRejection>,
    zone: Tz,
) -> axum::response::Result<Response> {
    let (mut tx, scope, scoped) = generate::writer(&store, &actor).await?;
    let Json(mut input) = body.map_err(|_| INVALID)?;
    let kind = input
        .kind
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("balance")
        .to_owned();
    let (value, significant) = generate::numeric(&input.value).ok_or(INVALID)?;
    if !(3..=128).contains(&input.code.chars().count())
        || input.user_id.is_empty()
        || significant.1.is_empty()
        || !matches!(kind.as_str(), "balance" | "concurrency" | "subscription")
        || !(0..=3650).contains(&input.bonus_validity_days.unwrap_or(0))
        || input
            .expires_in_days
            .is_some_and(|d| !(1..=3650).contains(&d))
    {
        return Err(INVALID.into());
    }
    if kind == "subscription" && input.group_id.is_none() {
        return Err(Error::Protected("", "group_id is required for subscription type").into());
    }
    if kind == "subscription" && input.validity_days.unwrap_or(0) == 0 {
        return Err(
            Error::Protected("", "validity_days must not be zero for subscription type").into(),
        );
    }
    input.kind = Some(kind);
    input.code = input.code.trim().to_owned();
    let expiry = generate::expiry(input.expires_at, input.expires_in_days, now())?;
    let key = proxies::create_key(&headers)?;
    let receipt = if key.is_empty() {
        None
    } else {
        let fp = json!([
            input.code,
            input.kind,
            significant,
            input.user_id,
            input.group_id,
            input.validity_days.unwrap_or(0),
            input.bonus_validity_days.unwrap_or(0),
            input.notes.as_deref().unwrap_or(""),
            input.expires_at,
            input.expires_in_days
        ])
        .to_string();
        let (receipt, prior) = proxies::Receipt::prepare(
            &store,
            &mut tx,
            &scope,
            key,
            proxies::Creation::RedeemTarget { scoped },
            &fp,
        )
        .await?;
        if let Some(data) = prior {
            tx.commit().await.map_err(Error::from)?;
            let mut res = success(data);
            res.headers_mut()
                .insert("x-idempotency-replayed", "true".parse().unwrap());
            return Ok(res);
        }
        Some(receipt)
    };
    let result = input.redeem(&mut tx, &locks, value, expiry, zone).await;
    // A storage error can also mean the rights savepoint could not be rolled back.
    // Only commit an unused fixed voucher on a confirmed business rejection.
    if matches!(&result, Err(Error::Data)) {
        return Err(Error::Data.into());
    }
    if let Some(receipt) = receipt {
        receipt
            .finish(&store, &mut tx, result.as_ref().ok())
            .await?;
    }
    tx.commit().await.map_err(Error::from)?;
    Ok(success(result?))
}
