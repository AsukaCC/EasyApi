use super::{AdminCredential, Error, Result, ScopedPermission, Store, rows::stamp, success};
use axum::{extract::State, response::Response};
use serde_json::{Number, Value, json};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};
mod input;
pub(super) mod member;
pub(super) mod write;

pub(super) async fn list(
    State(store): State<Store>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, ScopedPermission::PaymentPlansRead)
        .await?;
    ready(&mut tx).await?;
    let records = sqlx::query("SELECT * FROM admin_payment_plan_catalog ORDER BY sort_order,id")
        .fetch_all(&mut *tx)
        .await?;
    let plans = records.iter().map(plan).collect::<Result<Vec<_>>>()?;
    tx.commit().await?;
    Ok(success(Value::Array(plans)))
}

pub(super) async fn ready(db: &mut SqliteConnection) -> Result<()> {
    let ready:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation i
        LEFT JOIN legacy_stock_manifest s USING(singleton) LEFT JOIN legacy_payment_order_manifest o USING(singleton)
        WHERE (i.native_dispatch=1 AND s.source_id IS NULL AND o.source_id IS NULL) OR (i.native_dispatch=0 AND s.source_id=o.source_id))
        AND NOT EXISTS(SELECT 1 FROM legacy_plan_stock s LEFT JOIN payment_plan_details p USING(id) WHERE p.id IS NULL)")
        .fetch_one(&mut *db).await?;
    if !ready {
        return Err(Error::Data);
    }
    Ok(())
}

fn plan(row: &SqliteRow) -> Result<Value> {
    let mut out = product(row)?;
    out["stock_quantity"] = json!(row.try_get::<Option<i64>, _>("stock_quantity")?);
    out["stock_frozen"] = json!(row.try_get::<i64, _>("stock_frozen")?);
    out["created_at"] = json!(stamp(row.try_get("created_us")?)?);
    out["updated_at"] = json!(stamp(row.try_get("updated_us")?)?);
    Ok(out)
}

fn product(row: &SqliteRow) -> Result<Value> {
    let quantity: Option<i64> = row.try_get("stock_quantity")?;
    let frozen: i64 = row.try_get("stock_frozen")?;
    let mut out = json!({"stock_enabled":quantity.is_some(),"stock_available":quantity.map(|q|q-frozen),
        "for_sale":row.try_get::<bool,_>("for_sale")?});
    for key in [
        "id",
        "group_id",
        "name",
        "description",
        "features",
        "product_name",
        "validity_unit",
    ] {
        out[key] = json!(row.try_get::<String, _>(key)?);
    }
    for key in [
        "validity_days",
        "reset_card_count",
        "reset_card_validity_days",
        "sort_order",
    ] {
        out[key] = json!(row.try_get::<i64, _>(key)?);
    }
    for key in ["price", "original_price"] {
        if let Some(text) = row.try_get::<Option<String>, _>(key)? {
            let amount: Number = text.parse().map_err(|_| Error::Data)?;
            out[key] = json!(amount);
            out[format!("{key}_points")] = json!(amount);
        }
    }
    for key in ["currency", "group_platform", "group_name"] {
        if let Some(value) = row
            .try_get::<Option<String>, _>(key)?
            .filter(|s| !s.is_empty())
        {
            out[key] = json!(value);
        }
    }
    if let Some(rate) = row
        .try_get::<Option<i64>, _>("rate_units")?
        .filter(|v| *v != 0)
    {
        out["rate_multiplier"] = json!(crate::groups::account_rate_number(rate));
    }
    if let Some(raw) = row.try_get::<Option<String>, _>("config")? {
        let config: Value = serde_json::from_str(&raw).map_err(|_| Error::Data)?;
        for period in ["daily", "weekly", "monthly"] {
            let usd = format!("{period}_limit_usd");
            if let Some(value) = config[&usd].as_number() {
                out[usd] = json!(value);
                out[format!("{period}_limit_points")] = json!(value);
            }
        }
    }
    Ok(out)
}
