use super::{
    ModelPricing, Result,
    dto::Config,
    fixed::number,
    locale::{Text, translation},
    rates,
};
use chrono::DateTime;
use serde_json::{Number, Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

pub(crate) struct PlazaGroup {
    pub channel: String,
    pub platform: String,
    pub prices: Vec<ModelPricing>,
    pub image_tiers: [Option<Number>; 3],
    pub data: Value,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    name: String,
    description: String,
    platform: String,
    channel_id: String,
    subscription_type: String,
    rate_units: i64,
    is_exclusive: bool,
    i18n: String,
    config: String,
    model_pricing: Option<String>,
}

pub(crate) async fn plaza_groups(
    db: &mut SqliteConnection,
    user: Option<&str>,
    language: &str,
    now: DateTime<chrono_tz::Tz>,
) -> Result<Vec<PlazaGroup>> {
    // The showcase includes public subscriptions even before purchase. Either a grant
    // or an active subscription opens an exclusive group for its holder.
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT g.id,g.name,g.description,g.platform,g.subscription_type,g.rate_units,
                g.is_exclusive,g.i18n,g.config,cg.channel_id,g.admin_config->'model_pricing' AS model_pricing
        FROM managed_groups g JOIN model_channel_groups cg ON cg.group_id=g.id JOIN model_channels c ON c.id=cg.channel_id
        WHERE g.deleted_at IS NULL AND g.status='active' AND c.status='active' AND (g.is_exclusive=0
        OR EXISTS(SELECT 1 FROM user_allowed_groups a WHERE a.group_id=g.id AND a.user_id=?1)
        OR EXISTS(SELECT 1 FROM user_subscriptions s WHERE s.group_id=g.id AND s.user_id=?1 AND s.deleted_at IS NULL AND s.status='active' AND s.expires_at_us>?2))
        ORDER BY g.rate_units,g.name,g.id"
    )
    .bind(user)
    .bind(now.timestamp_micros())
    .fetch_all(&mut *db)
    .await?;
    let profile = match user {
        Some(id) => Some((id, rates::profile(db, id, now).await?)),
        None => None,
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let config: Config = serde_json::from_str(&row.config)?;
        let labels: BTreeMap<String, Text> = serde_json::from_str(&row.i18n)?;
        let label = translation(language, &labels);
        let mut data = json!({
            "id": row.id,
            "platform": row.platform,
            "subscription_type": row.subscription_type,
            "rate_multiplier": number(row.rate_units.into(), 4),
            "name": label.map(|t| &t.name).filter(|v| !v.is_empty()).unwrap_or(&row.name),
            "description": label.map(|t| &t.description).filter(|v| !v.is_empty()).unwrap_or(&row.description),
            "is_exclusive": row.is_exclusive,
            "peak_rate_enabled": config.peak_rate_enabled,
            "peak_start": config.peak_start,
            "peak_end": config.peak_end,
            "peak_rate_multiplier": config.peak_rate_multiplier,
            "image_rate_independent": config.image_rate_independent,
            "image_rate_multiplier": config.image_rate_multiplier
        });
        if let Some((id, p)) = &profile {
            let coeff = p
                .coefficient(db, id, &row.id, &config.dynamic_rate_rules, now.to_utc())
                .await?;
            data["user_rate_multiplier"] = json!(number(coeff, 8));
        }
        let prices: Option<Vec<ModelPricing>> =
            serde_json::from_str(row.model_pricing.as_deref().unwrap_or("null"))?;
        out.push(PlazaGroup {
            channel: row.channel_id,
            platform: row.platform,
            prices: prices.unwrap_or_default(),
            image_tiers: [
                config.image_price_1k,
                config.image_price_2k,
                config.image_price_4k,
            ],
            data,
        });
    }
    Ok(out)
}
