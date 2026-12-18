use super::{Error, Result, Store, product, ready, success};
use crate::payment_config::limits::{Channel, available, official_alipay};
use crate::user_directory::{
    balance_write::read_config, payment_orders::member::payment_owner_role,
};
use axum::{
    extract::State,
    http::{HeaderMap, header},
    response::Response,
};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};

pub(in crate::user_directory) async fn limits(
    State(store): State<Store>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    payment_owner_role(&store, &mut tx, &h).await?;
    let (rows, alipay, wxpay) = channels(&mut tx).await?;
    tx.commit().await?;
    Ok(success(available(&rows, &alipay, &wxpay)))
}

pub(in crate::user_directory) async fn channels(
    db: &mut SqliteConnection,
) -> Result<(Vec<Channel>, String, String)> {
    let imported:Option<(String,String,String)>=sqlx::query_as("SELECT s.channels,s.alipay_source,s.wxpay_source
        FROM checkout_channel_snapshot s JOIN certified_payment_config c USING(singleton,source_id)").fetch_optional(&mut *db).await?;
    let (mut rows, mut alipay, mut wxpay) = if let Some((raw, alipay, wxpay)) = imported {
        let mut channels: Vec<Channel> =
            serde_json::from_str(&raw).map_err(|_| Error::PaymentConfigUnproven)?;
        let removed = crate::user_directory::provider_directory::removed_ids(db).await?;
        if !removed.is_empty() {
            if channels.iter().any(|c| c.instance.is_none()) {
                return Err(Error::PaymentConfigUnproven);
            }
            channels.retain(|c| {
                c.instance
                    .as_ref()
                    .is_some_and(|i| !removed.contains(&i.id.to_string()))
            });
        }
        (channels, alipay, wxpay)
    } else {
        let native:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1)
            AND NOT EXISTS(SELECT 1 FROM legacy_payment_config) AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest)
            AND NOT EXISTS(SELECT 1 FROM checkout_channel_snapshot)").fetch_one(&mut *db).await?;
        if !native {
            return Err(Error::PaymentConfigUnproven);
        }
        (Vec::new(), String::new(), String::new())
    };
    let overrides: (Option<String>,Option<String>) = sqlx::query_as(
        "SELECT max(CASE WHEN name='payment_visible_method_alipay_source' THEN value END),
                max(CASE WHEN name='payment_visible_method_wxpay_source' THEN value END)
         FROM current_payment_overrides WHERE name IN ('payment_visible_method_alipay_source','payment_visible_method_wxpay_source')"
    ).fetch_one(&mut *db).await?;
    if let Some(value) = overrides.0 {
        alipay = value;
    }
    if let Some(value) = overrides.1 {
        wxpay = value;
    }
    let local: Vec<String> =
        sqlx::query_scalar("SELECT channel FROM active_payment_channels ORDER BY id")
            .fetch_all(db)
            .await?;
    for raw in local {
        rows.push(serde_json::from_str(&raw).map_err(|_| Error::PaymentConfigUnproven)?);
    }
    Ok((rows, alipay, wxpay))
}

pub(in crate::user_directory) async fn config(
    State(store): State<Store>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    payment_owner_role(&store, &mut tx, &h).await?;
    let cfg = read_config(&mut tx).await?;
    tx.commit().await?;
    Ok(success(cfg))
}

pub(in crate::user_directory) async fn list(
    State(store): State<Store>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    payment_owner_role(&store, &mut tx, &h).await?;
    let cfg = read_config(&mut tx).await?;
    let plans = sale_plans(&mut tx, &h, &cfg).await?;
    tx.commit().await?;
    Ok(success(Value::Array(plans)))
}

async fn sale_plans(db: &mut SqliteConnection, h: &HeaderMap, cfg: &Value) -> Result<Vec<Value>> {
    let mut plans = Vec::new();
    if cfg["subscription_enabled"]
        .as_bool()
        .ok_or(Error::PaymentConfigUnproven)?
    {
        ready(db).await?;
        let lang = h
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let rows = sqlx::query(
            "SELECT p.*,g.i18n FROM admin_payment_plan_catalog p
            JOIN managed_groups g ON g.id=p.group_id AND g.deleted_at IS NULL
            WHERE p.for_sale=1 ORDER BY p.sort_order,p.id",
        )
        .fetch_all(db)
        .await?;
        for row in rows {
            plans.push(member_product(&row, lang)?);
        }
    }
    Ok(plans)
}

pub(in crate::user_directory) async fn checkout(
    State(store): State<Store>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let (owner, _) = payment_owner_role(&store, &mut tx, &h).await?;
    let (rows, alipay, wxpay) = channels(&mut tx).await?;
    let mut out = available(&rows, &alipay, &wxpay);
    let cfg = read_config(&mut tx).await?;
    let deep_link = cfg["alipay_mobile_precreate_deep_link"] == true
        && official_alipay(&rows, &alipay).ok_or(Error::Protected(
            "INVALID_PAYMENT_VISIBLE_METHOD_SOURCE",
            "alipay source must be one of the supported payment providers",
        ))?;
    for field in [
        "balance_disabled",
        "subscription_enabled",
        "balance_recharge_multiplier",
        "recharge_bonus_tiers",
        "subscription_usd_to_cny_rate",
        "recharge_fee_rate",
        "help_text",
        "help_image_url",
        "alipay_force_qrcode",
    ] {
        out[field] = cfg[field].clone();
    }
    out["stripe_publishable_key"] = json!(cfg["stripe_publishable_key"].as_str().unwrap_or(""));
    out["alipay_mobile_precreate_deep_link"] = json!(deep_link);
    let mut plans = sale_plans(&mut tx, &h, &cfg).await?;
    for plan in &mut plans {
        let obj = plan.as_object_mut().ok_or(Error::Data)?;
        obj.remove("sort_order");
        obj.remove("for_sale");
        let features = obj["features"]
            .as_str()
            .ok_or(Error::Data)?
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        obj.insert("features".into(), json!(features));
    }
    out["plans"] = Value::Array(plans);
    let mut wallet = crate::auth::wallet_summary(&mut tx, &owner).await?;
    wallet
        .as_object_mut()
        .ok_or(Error::Data)?
        .remove("total_recharged");
    out["wallet"] = wallet;
    tx.commit().await?;
    Ok(success(out))
}

fn member_product(row: &SqliteRow, lang: &str) -> Result<Value> {
    let mut out = product(row)?;
    let raw: Option<String> = row.try_get("config")?;
    let peak_default = i64::from(raw.is_some());
    let config: Value =
        serde_json::from_str(raw.as_deref().unwrap_or("{}")).map_err(|_| Error::Data)?;
    let i18n: Option<String> = row.try_get("i18n")?;
    let name = row
        .try_get::<Option<String>, _>("group_name")?
        .unwrap_or_default();
    out["group_name"] = json!(
        crate::groups::localized_name(lang, i18n.as_deref().unwrap_or("{}"), name)
            .map_err(|_| Error::Data)?
    );
    out["group_platform"] = json!(
        row.try_get::<Option<String>, _>("group_platform")?
            .unwrap_or_default()
    );
    out["rate_multiplier"] = json!(crate::groups::account_rate_number(
        row.try_get::<Option<i64>, _>("rate_units")?.unwrap_or(0)
    ));
    out["peak_rate_enabled"] = json!(config["peak_rate_enabled"].as_bool().unwrap_or(false));
    for key in ["peak_start", "peak_end"] {
        out[key] = json!(config[key].as_str().unwrap_or(""));
    }
    out["peak_rate_multiplier"] = config
        .get("peak_rate_multiplier")
        .cloned()
        .unwrap_or_else(|| json!(peak_default));
    for period in ["daily", "weekly", "monthly"] {
        let usd = format!("{period}_limit_usd");
        out[format!("{period}_limit_points")] = config[&usd].clone();
        out[&usd] = config[&usd].clone();
    }
    Ok(out)
}
