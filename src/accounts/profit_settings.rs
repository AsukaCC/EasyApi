use super::{Error, Result, account_id};
use crate::{
    Store,
    auth::{Admin, Subject},
    decimal::Decimal,
    groups::point_number,
    proxies,
};
use axum::{
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::StatusCode,
    response::Response,
};
use serde::{
    Deserialize, Deserializer,
    de::{IgnoredAny, MapAccess, Visitor},
};
use serde_json::{Number, Value, json};

// Run only when creating the binding: a later admin edit or clear takes precedence.
pub(super) async fn import_archived(
    db: &mut sqlx::SqliteConnection,
    source: &str,
    target: &str,
) -> Result<()> {
    let archived: Option<(String, i64, i64)> = sqlx::query_as(
        "SELECT subscription_cost_points,created_us,updated_us
         FROM legacy_account_profit_settings WHERE account_id=?",
    )
    .bind(source)
    .fetch_optional(&mut *db)
    .await?;
    if let Some((cost, created, updated)) = archived {
        let units = crate::groups::point_units(&cost, 10).map_err(|_| Error::Storage)?;
        if units < 0 {
            return Err(Error::Storage);
        }
        let stamp = |us| {
            chrono::DateTime::from_timestamp_micros(us)
                .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
                .ok_or(Error::Storage)
        };
        sqlx::query("INSERT INTO account_profit_settings(account_id,cost_e10,created_at,updated_at) VALUES(?,?,?,?)")
            .bind(target).bind(units.to_string()).bind(stamp(created)?).bind(stamp(updated)?)
            .execute(db).await?;
    }
    Ok(())
}

// Gin accepts null, ignores unknown fields and matches keys case-insensitively.
struct Settings;
impl<'de> Visitor<'de> for Settings {
    type Value = Option<f64>;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an account profit settings object")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<Self::Value, M::Error> {
        let mut result = None;
        while let Some(key) = map.next_key::<String>()? {
            if key.eq_ignore_ascii_case("subscription_cost_points") {
                let value: Option<&serde_json::value::RawValue> = map.next_value()?;
                result = value
                    .map(|raw| {
                        let n = raw.get().parse::<f64>().ok().filter(|n| n.is_finite());
                        n.ok_or_else(|| serde::de::Error::custom("invalid cost"))
                    })
                    .transpose()?;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(result)
    }
}

fn cost_units(bytes: &[u8]) -> Result<Option<i128>> {
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let raw = <&serde_json::value::RawValue>::deserialize(&mut decoder)
        .map_err(|_| Error::Bad("Invalid request body"))?;
    if raw.get() == "null" {
        return Ok(None);
    }
    let cost = serde_json::Deserializer::from_str(raw.get())
        .deserialize_map(Settings)
        .map_err(|_| Error::Bad("Invalid request body"))?;
    let Some(cost) = cost else { return Ok(None) };
    if cost < 0.0 {
        return Err(Error::Bad(
            "subscription_cost_points must be a finite number greater than or equal to 0",
        ));
    }
    // The Go JSON boundary and lib/pq pass a float64's shortest decimal text to NUMERIC.
    let wire = Number::from_f64(cost).ok_or(Error::Bad("Invalid request body"))?;
    let units = Decimal::magnitude(&wire)
        .and_then(|v| v.units(10))
        .filter(|n| *n < 10_i128.pow(20))
        .ok_or(Error::ProxyFailure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "",
            "internal error",
        ))?;
    Ok(Some(units))
}

async fn save(
    store: &Store,
    who: &Subject,
    id: &str,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Value> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    proxies::authorize_write(&mut tx, who).await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE id=? AND deleted_at IS NULL)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(Error::ProxyFailure(
            StatusCode::NOT_FOUND,
            "",
            "Account not found",
        ));
    }
    let result = if let Some(units) = cost_units(&proxies::body_bytes(body)?)? {
        let updated_at: String = sqlx::query_scalar(
            "INSERT INTO account_profit_settings(account_id,cost_e10) VALUES(?,?)
             ON CONFLICT(account_id) DO UPDATE SET cost_e10=excluded.cost_e10,updated_at=excluded.updated_at
             RETURNING updated_at").bind(id).bind(units.to_string()).fetch_one(&mut *tx).await?;
        json!({"subscription_cost_points":point_number(units,10),"updated_at":updated_at})
    } else {
        sqlx::query("DELETE FROM account_profit_settings WHERE account_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        json!({})
    };
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn update(
    State(store): State<Store>,
    Admin(who): Admin,
    Path(raw): Path<String>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    Ok(proxies::success(
        save(&store, &who, &account_id(&raw)?, body).await?,
    ))
}
