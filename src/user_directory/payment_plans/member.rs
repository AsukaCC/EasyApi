use super::{Error, Result, Store, success};
use crate::payment_config::limits::{Channel, available, official_alipay};
use crate::user_directory::{balance_write, payment_orders::member::payment_owner_role};
use axum::{extract::State, http::HeaderMap, response::Response};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(in crate::user_directory) async fn checkout_config(db: &mut SqliteConnection) -> Result<Value> {
    balance_write::read_config(db).await
}

pub(in crate::user_directory) async fn limits(
    State(store): State<Store>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let (_, role) = payment_owner_role(&store, &mut tx, &h).await?;
    let (rows, alipay, wxpay) = channels(&mut tx).await?;
    let limits = available(&rows, &alipay, &wxpay);
    if role != "admin" && !has_checkout_method(&limits) {
        return Err(Error::PaymentFeatureDisabled);
    }
    tx.commit().await?;
    Ok(success(limits))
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

// Use the same effective providers, source selection and currency as checkout.
// An unreconciled import must not advertise a usable payment method.
pub(crate) async fn payment_configured(db: &mut SqliteConnection) -> Result<bool> {
    let (rows, alipay, wxpay) = match channels(db).await {
        Ok(data) => data,
        Err(Error::PaymentConfigUnproven) => return Ok(false),
        Err(error) => return Err(error),
    };
    Ok(has_checkout_method(&available(&rows, &alipay, &wxpay)))
}

fn has_checkout_method(limits: &Value) -> bool {
    limits["methods"].as_object().is_some_and(|methods| {
        methods.iter().any(|(method, limit)| {
            !method.trim().is_empty()
                && limit["currency"]
                    .as_str()
                    .is_some_and(|c| c.trim().eq_ignore_ascii_case("CNY"))
        })
    })
}

pub(in crate::user_directory) async fn config(
    State(store): State<Store>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let (_, role) = payment_owner_role(&store, &mut tx, &h).await?;
    let cfg = checkout_config(&mut tx).await?;
    if role != "admin" && cfg["enabled"] != true {
        return Err(Error::PaymentFeatureDisabled);
    }
    tx.commit().await?;
    Ok(success(cfg))
}

pub(in crate::user_directory) async fn checkout(
    State(store): State<Store>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let (owner, role) = payment_owner_role(&store, &mut tx, &h).await?;
    let (rows, alipay, wxpay) = channels(&mut tx).await?;
    let mut out = available(&rows, &alipay, &wxpay);
    if role != "admin" && !has_checkout_method(&out) {
        return Err(Error::PaymentFeatureDisabled);
    }
    let cfg = checkout_config(&mut tx).await?;
    let deep_link = cfg["alipay_mobile_precreate_deep_link"] == true
        && official_alipay(&rows, &alipay).ok_or(Error::Protected(
            "INVALID_PAYMENT_VISIBLE_METHOD_SOURCE",
            "alipay source must be one of the supported payment providers",
        ))?;
    for field in [
        "balance_disabled",
        "balance_recharge_multiplier",
        "recharge_bonus_tiers",
        "recharge_fee_rate",
        "help_text",
        "help_image_url",
        "alipay_force_qrcode",
    ] {
        out[field] = cfg[field].clone();
    }
    out["stripe_publishable_key"] = json!(cfg["stripe_publishable_key"].as_str().unwrap_or(""));
    out["alipay_mobile_precreate_deep_link"] = json!(deep_link);
    let mut wallet = crate::auth::wallet_summary(&mut tx, &owner).await?;
    wallet
        .as_object_mut()
        .ok_or(Error::Data)?
        .remove("total_recharged");
    out["wallet"] = wallet;
    tx.commit().await?;
    Ok(success(out))
}
