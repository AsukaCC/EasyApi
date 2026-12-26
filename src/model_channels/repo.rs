use super::{Error, Result};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
};
use sqlx::{Sqlite, SqliteConnection, Transaction};

async fn begin<'a>(
    store: &'a Store,
    actor: &AdminCredential,
    write: bool,
) -> Result<Transaction<'a, Sqlite>> {
    let mut tx = if write {
        store.0.begin_with("BEGIN IMMEDIATE").await?
    } else {
        store.0.begin().await?
    };
    let owner = actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &owner).await? {
        return Err(Error::Locked);
    }
    Ok(tx)
}
pub(super) async fn authorize_read(store: &Store, actor: &AdminCredential) -> Result<()> {
    begin(store, actor, false).await?.commit().await?;
    Ok(())
}

#[derive(Clone, Copy, Default, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub(crate) enum BillingSource {
    #[default]
    ChannelMapped,
    Requested,
    Upstream,
    ResponseModel,
}

pub(crate) struct BillingChannel {
    pub source: BillingSource,
    pub id: String,
    pub use_customer_cost: bool,
    pub prices: Vec<crate::groups::ModelPricing>,
    pub(super) group_platform: String,
    pub(super) stats_rules: Vec<super::config::StatsRule<crate::groups::ModelPricing>>,
}

pub(crate) async fn billing_channel(
    db: &mut SqliteConnection,
    group: Option<&str>,
) -> std::result::Result<Option<BillingChannel>, sqlx::Error> {
    let Some(group) = group else { return Ok(None) };
    let row: Option<(String, String, bool, String, String, BillingSource)> = sqlx::query_as(
        "SELECT c.id, p.platform, c.config->>'apply_pricing_to_account_stats',
                c.config->'model_pricing', c.config->'account_stats_pricing_rules', coalesce(nullif(c.config->>'billing_model_source',''),'channel_mapped')
         FROM model_channel_groups g JOIN model_channels c ON c.id=g.channel_id
         JOIN groups p ON p.id=g.group_id WHERE g.group_id=? AND c.status='active'",
    )
    .bind(group)
    .fetch_optional(db)
    .await?;
    row.map(
        |(id, group_platform, use_customer_cost, raw, rules, source)| {
            let prices = serde_json::from_str(&raw).map_err(|e| sqlx::Error::Decode(e.into()))?;
            Ok(BillingChannel {
                source,
                id,
                use_customer_cost,
                prices,
                group_platform,
                stats_rules: serde_json::from_str(&rules)
                    .map_err(|e| sqlx::Error::Decode(e.into()))?,
            })
        },
    )
    .transpose()
}

#[derive(Default)]
pub(crate) struct Routing {
    source: BillingSource,
    model_mapping: super::config::Mapping,
    allowed_prices: Option<Vec<crate::groups::ModelPricing>>,
}

impl Routing {
    pub(crate) fn targets(&self, platform: &str) -> impl Iterator<Item = &str> {
        self.model_mapping
            .get(platform)
            .into_iter()
            .flat_map(|map| map.values().map(String::as_str))
    }

    pub(crate) fn mapped(&self, platform: &str, model: &str) -> Option<&str> {
        let rows = self.model_mapping.get(platform)?;
        let requested = model.to_lowercase();
        let mut wildcard = None;
        for (source, target) in rows {
            let lower = source.to_lowercase();
            if let Some(prefix) = lower.strip_suffix('*') {
                if requested.starts_with(prefix) {
                    wildcard = Some(target.as_str());
                }
            } else if lower == requested {
                return (!target.is_empty()).then_some(target.as_str());
            }
        }
        wildcard.filter(|target| !target.is_empty())
    }

    pub(crate) fn restricted(&self, platform: &str, model: &str) -> bool {
        let model = match self.source {
            BillingSource::Upstream => return false,
            BillingSource::Requested => model,
            _ => self.mapped(platform, model).unwrap_or(model),
        };
        self.excludes(platform, model)
    }

    pub(crate) fn restricts_upstream(&self) -> bool {
        self.source == BillingSource::Upstream && self.allowed_prices.is_some()
    }

    pub(crate) fn upstream_restricted(&self, platform: &str, model: &str) -> bool {
        self.restricts_upstream() && !model.is_empty() && self.excludes(platform, model)
    }

    fn excludes(&self, platform: &str, model: &str) -> bool {
        self.allowed_prices
            .as_ref()
            .is_some_and(|prices| super::config::platform_price(prices, platform, model).is_none())
    }
}

pub(crate) async fn routing(
    db: &mut SqliteConnection,
    group: Option<&str>,
) -> std::result::Result<Routing, sqlx::Error> {
    let Some(group) = group else {
        return Ok(Routing::default());
    };
    let row: Option<(String, BillingSource, Option<String>)> = sqlx::query_as(
        "SELECT c.config->'model_mapping', coalesce(nullif(c.config->>'billing_model_source',''),'channel_mapped'),
                CASE WHEN c.config->>'restrict_models'=1 THEN coalesce(c.config->'model_pricing','[]') END
         FROM model_channel_groups g JOIN model_channels c ON c.id=g.channel_id
         WHERE g.group_id=? AND c.status='active'",
    )
    .bind(group)
    .fetch_optional(db)
    .await?;
    let Some((mapping, source, prices)) = row else {
        return Ok(Routing::default());
    };
    let decode = |e: serde_json::Error| sqlx::Error::Decode(e.into());
    Ok(Routing {
        source,
        model_mapping: serde_json::from_str(&mapping).map_err(decode)?,
        allowed_prices: prices
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(decode)?,
    })
}
