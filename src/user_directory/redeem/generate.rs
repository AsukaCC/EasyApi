use super::{AdminCredential, Error, Row, ScopedPermission, Store, json, now, success};
use crate::{decimal::Decimal, proxies, wallet::Amount};
use axum::{
    extract::{Json, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Number, Value};
use sqlx::SqliteConnection;

#[derive(Deserialize)]
pub(super) struct Input {
    count: i64,
    #[serde(rename = "type")]
    kind: String,
    value: Option<Number>,
    group_id: Option<String>,
    validity_days: Option<i32>,
    bonus_validity_days: Option<i32>,
    expires_at: Option<DateTime<Utc>>,
    expires_in_days: Option<i32>,
}

const INVALID: Error = Error::Protected(
    "",
    "Invalid request: invalid redeem code generation parameters",
);
const STORAGE: proxies::Error = proxies::Error::ProxyFailure(
    StatusCode::INTERNAL_SERVER_ERROR,
    "",
    "Internal server error",
);

impl Input {
    fn expires(&self, at: i64) -> super::Result<Option<i64>> {
        if !(1..=100).contains(&self.count)
            || !matches!(
                self.kind.as_str(),
                "balance" | "concurrency" | "subscription"
            )
            || !(0..=3650).contains(&self.bonus_validity_days.unwrap_or(0))
            || self
                .expires_in_days
                .is_some_and(|d| !(1..=3650).contains(&d))
        {
            return Err(INVALID);
        }
        expiry(self.expires_at, self.expires_in_days, at)
    }

    async fn insert(
        &self,
        db: &mut SqliteConnection,
        expires: Option<i64>,
        value: Amount,
    ) -> Result<(Value, ()), proxies::Error> {
        if expires.is_some_and(|t| t <= now()) {
            return Err(proxies::Error::ProxyFailure(
                StatusCode::CONFLICT,
                "REDEEM_CODE_EXPIRED",
                "redeem code expired",
            ));
        }
        let mut bonus = i64::from(self.bonus_validity_days.unwrap_or(0));
        if self.kind == "balance" && bonus == 0 {
            bonus = crate::settings::bonus_validity_days(db).await?;
        }
        let (group, validity) = if self.kind == "subscription" {
            let raw = self.group_id.as_deref().ok_or(STORAGE)?;
            let id = uuid::Uuid::parse_str(raw).map_err(|_| STORAGE)?.to_string();
            let kind = sqlx::query_scalar::<_, String>(
                "SELECT subscription_type FROM managed_groups WHERE id=? AND deleted_at IS NULL",
            )
            .bind(&id)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(proxies::Error::ProxyFailure(
                StatusCode::NOT_FOUND,
                "GROUP_NOT_FOUND",
                "group not found",
            ))?;
            if kind != "subscription" {
                return Err(STORAGE);
            }
            (
                Some(id),
                self.validity_days.filter(|d| *d > 0).unwrap_or(30),
            )
        } else {
            (None, 0)
        };
        let mut items = Vec::with_capacity(self.count as usize);
        let amount = value.text();
        for _ in 0..self.count {
            let mut random = [0_u8; 16];
            getrandom::fill(&mut random).map_err(|_| STORAGE)?;
            let row: Row = sqlx::query_as("INSERT INTO redeem_codes(id, code, type, value, status, created_us, expires_us, group_id, validity_days, bonus_validity_days, notes) VALUES(?,?,?,?,'unused',?,?,?,?,?,'') RETURNING *")
                .bind(uuid::Uuid::now_v7().to_string()).bind(hex::encode(random)).bind(&self.kind)
                .bind(&amount).bind(now()).bind(expires).bind(&group).bind(validity).bind(bonus)
                .fetch_one(&mut *db).await.map_err(|_| STORAGE)?;
            items.push(row.admin_value(now()).map_err(|_| STORAGE)?);
        }
        Ok((json!(items), ()))
    }
}

pub(super) async fn handler(
    State(store): State<Store>,
    credential: AdminCredential,
    headers: HeaderMap,
    body: Result<Json<Input>, JsonRejection>,
) -> axum::response::Result<Response> {
    let (tx, scope, scoped) = writer(&store, &credential).await?;
    let Json(input) = body.map_err(|_| INVALID)?;
    let expires = input.expires(now())?;
    let number = input.value.clone().unwrap_or_else(|| 0.into());
    let (value, (negative, digits, point)) = numeric(&number).ok_or(INVALID)?;
    let fingerprint = json!([
        input.count,
        input.kind,
        negative,
        digits,
        point,
        input.group_id,
        input.validity_days.unwrap_or(0),
        input.bonus_validity_days.unwrap_or(0),
        input.expires_at,
        input.expires_in_days
    ])
    .to_string();
    let key = proxies::create_key(&headers)?;
    let (data, created) = proxies::create_once_on(
        &store,
        tx,
        &scope,
        key,
        proxies::Creation::RedeemGeneration { scoped },
        &fingerprint,
        async |db| input.insert(db, expires, value).await,
    )
    .await?;
    let mut response = success(data);
    if created.is_none() {
        response
            .headers_mut()
            .insert("x-idempotency-replayed", "true".parse().unwrap());
    }
    Ok(response)
}

pub(super) fn expiry(
    absolute: Option<DateTime<Utc>>,
    days: Option<i32>,
    at: i64,
) -> super::Result<Option<i64>> {
    match (absolute, days) {
        (Some(_), Some(_)) => Err(Error::Protected(
            "REDEEM_CODE_EXPIRY_CONFLICT",
            "expires_at and expires_in_days cannot both be set",
        )),
        (Some(t), None) if t.timestamp_micros() <= at => Err(Error::Protected(
            "REDEEM_CODE_EXPIRES_AT_INVALID",
            "expires_at must be in the future",
        )),
        (Some(t), None) => Ok(Some(t.timestamp_micros())),
        (None, days) => Ok(days.map(|d| at + i64::from(d) * 86_400_000_000)),
    }
}

pub(super) async fn writer(
    store: &Store,
    credential: &AdminCredential,
) -> super::Result<(sqlx::Transaction<'static, sqlx::Sqlite>, String, bool)> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let (owner, scope, scoped) = match credential {
        AdminCredential::Unrestricted(_) => {
            let owner = credential
                .actor_on(&mut tx, ScopedPermission::FullAccess)
                .await?;
            let scope = format!("admin:{owner}");
            (owner, scope, false)
        }
        AdminCredential::Key(key) => {
            let (owner, policy) = key.verified_policy(&mut tx).await?;
            ScopedPermission::FullAccess.authorize_policy(&policy)?;
            (owner, key.receipt_scope(&policy)?, true)
        }
    };
    if !crate::admin_compliance::accepted_on(&mut tx, &owner)
        .await
        .map_err(Error::from)?
    {
        return Err(Error::Compliance);
    }
    Ok((tx, scope, scoped))
}

pub(super) fn numeric(number: &Number) -> Option<(Amount, (bool, String, i64))> {
    let decimal = Decimal::magnitude(number)?;
    let units = decimal.units(8)?;
    let neg = number.as_str().starts_with('-') && !decimal.digits.is_empty();
    let amount = Amount::from_units(if neg { -units } else { units })?;
    let point = if decimal.digits.is_empty() {
        0
    } else {
        decimal.point
    };
    Some((amount, (neg, decimal.digits, point)))
}
