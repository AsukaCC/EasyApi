use super::super::{Error, Result, success};
use crate::{Store, wallet::Amount};
use axum::{extract::State, response::Response};
use serde_json::json;
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

pub(super) async fn require_native(db: &mut SqliteConnection) -> Result<()> {
    let ok:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation i JOIN wallet_recharge_policy USING(singleton) WHERE i.native_dispatch=1 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest) AND NOT EXISTS(SELECT 1 FROM legacy_payment_config))").fetch_one(db).await?;
    if ok {
        Ok(())
    } else {
        Err(Error::WalletPolicyUnavailable)
    }
}
pub(super) async fn require_receipt_source(db: &mut SqliteConnection) -> Result<()> {
    let verified: bool = sqlx::query_scalar("SELECT EXISTS(
        SELECT 1 FROM legacy_usage_manifest u JOIN legacy_grant_manifest g USING(singleton,source_id)
        JOIN legacy_admin_balance_manifest b USING(singleton,source_id)
        JOIN legacy_admin_extend_manifest e USING(singleton,source_id)
        WHERE e.scoped_records IS NOT NULL)")
        .fetch_one(db).await?;
    if verified {
        Ok(())
    } else {
        Err(Error::WalletPolicyUnavailable)
    }
}

pub(super) async fn require_adjustment(db: &mut SqliteConnection, owner: &str) -> Result<()> {
    let native: Option<bool> =
        sqlx::query_scalar("SELECT native_dispatch FROM installation WHERE singleton=1")
            .fetch_optional(&mut *db)
            .await?;
    if native != Some(false) {
        return require_native(db).await;
    }
    require_receipt_source(db).await?;
    // Every imported owner has grant and hold openings. Locally created users have neither.
    let ready: bool = sqlx::query_scalar("SELECT EXISTS(
        SELECT 1 FROM legacy_usage_manifest u JOIN legacy_wallet_history_manifest w USING(singleton,source_id)
        JOIN legacy_point_manifest p USING(singleton,source_id) JOIN legacy_hold_manifest h USING(singleton,source_id)
        JOIN wallet_recharge_policy r USING(singleton)
        LEFT JOIN legacy_grant_openings g ON g.user_id=?1 LEFT JOIN legacy_hold_openings o ON o.user_id=?1
        WHERE w.records=p.records AND ((g.matches_opening AND o.matches_opening) OR (g.user_id IS NULL AND o.user_id IS NULL))
        AND NOT EXISTS(SELECT 1 FROM legacy_hold_grant_differences d JOIN wallet_bonus_grants b ON b.id=d.grant_id WHERE b.user_id=?1)
        )")
        .bind(owner).fetch_one(db).await?;
    if ready {
        Ok(())
    } else {
        Err(Error::WalletPolicyUnavailable)
    }
}

async fn tiers(db: &mut SqliteConnection) -> Result<BTreeMap<i128, i128>> {
    let raw: String =
        sqlx::query_scalar("SELECT tiers FROM wallet_recharge_policy WHERE singleton=1")
            .fetch_one(db)
            .await?;
    let map = crate::wallet::recharge_tiers(&raw).map_err(|_| Error::WalletPolicyUnavailable)?;
    Ok(map)
}
pub(super) async fn recharge_rewards(db: &mut SqliteConnection, cents: i128) -> Result<Amount> {
    let config = tiers(db).await?;
    let rate = config.range(..=cents).next_back().map_or(0, |(_, n)| *n);
    let bonus = Amount::from_units(cents * rate * 100).ok_or(Error::BadUpdate)?;
    Ok(bonus)
}

pub(in crate::user_directory) async fn payment_config(
    State(store): State<Store>,
    credential: super::AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, super::ScopedPermission::FullAccess)
        .await?;
    let cfg = read_config(&mut tx).await?;
    tx.commit().await?;
    Ok(success(cfg))
}

pub(in crate::user_directory) async fn read_config(
    db: &mut SqliteConnection,
) -> Result<serde_json::Value> {
    Ok(config_snapshot(db).await?.1)
}

pub(super) async fn config_snapshot(
    db: &mut SqliteConnection,
) -> Result<(crate::payment_config::Inputs, serde_json::Value)> {
    use crate::payment_config::{Inputs, display, public_enabled, source_tiers};
    let snapshot: Option<(String, Option<String>, bool)> = sqlx::query_as(
        "SELECT settings,CASE WHEN c.stripe_instances>(SELECT count(*) FROM removed_payment_providers r WHERE r.source_id=c.source_id AND r.enabled_stripe=1) THEN stripe_publishable_key END,public_enabled FROM certified_payment_config c",
    )
    .fetch_optional(&mut *db)
    .await?;
    let imported = snapshot.is_some();
    let (mut inputs, pk) = if let Some((raw, pk, visible)) = snapshot {
        let inputs: Inputs =
            serde_json::from_str(&raw).map_err(|_| Error::WalletPolicyUnavailable)?;
        if visible != public_enabled(&inputs) {
            return Err(Error::WalletPolicyUnavailable);
        }
        (inputs, pk)
    } else {
        require_native(db).await?;
        (Inputs::new(), None)
    };
    // Older candidate databases stored the two method sources in the channel snapshot.
    if let Some((alipay, wxpay)) = sqlx::query_as::<_, (String, String)>(
        "SELECT s.alipay_source,s.wxpay_source FROM checkout_channel_snapshot s
         JOIN certified_payment_config c USING(singleton,source_id)",
    )
    .fetch_optional(&mut *db)
    .await?
    {
        inputs.insert("payment_visible_method_alipay_source".into(), alipay);
        inputs.insert("payment_visible_method_wxpay_source".into(), wxpay);
    }
    let overrides: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM current_payment_overrides")
            .fetch_all(&mut *db)
            .await?;
    inputs.extend(overrides);
    let wallet = tiers(db).await?;
    let wallet = json!(crate::wallet::tier_values(wallet));
    let levels = if imported || inputs.contains_key("recharge_bonus_percent_tiers") {
        let levels = source_tiers(&inputs).map_err(|_| Error::WalletPolicyUnavailable)?;
        if levels != wallet && !(levels.is_null() && wallet == json!([])) {
            return Err(Error::WalletPolicyUnavailable);
        }
        levels
    } else {
        wallet
    };
    let enabled: bool = sqlx::query_scalar("SELECT admin_enabled FROM payment_feature_flags")
        .fetch_one(&mut *db)
        .await?;
    inputs.insert("payment_enabled".into(), enabled.to_string());
    let pk = match pk {
        Some(key) => key,
        None => sqlx::query_scalar(
            "SELECT publishable_key FROM active_payment_channels WHERE channel->>'provider'='stripe' ORDER BY id LIMIT 1",
        )
        .fetch_optional(&mut *db)
        .await?
        .unwrap_or_default(),
    };
    let env = std::env::var("ALIPAY_MOBILE_PRECREATE_DEEP_LINK").ok();
    let mut cfg = display(&inputs, &pk, levels, env.as_deref())
        .map_err(|_| Error::WalletPolicyUnavailable)?;
    let fields = cfg.as_object_mut().ok_or(Error::PaymentConfigUnproven)?;
    fields.remove("subscription_enabled");
    fields.remove("subscription_usd_to_cny_rate");
    // Older sites could disable recharge while selling plans. Payment availability
    // now follows the payment feature and its visibility settings.
    fields.insert("balance_disabled".into(), serde_json::Value::Bool(false));
    Ok((inputs, cfg))
}
