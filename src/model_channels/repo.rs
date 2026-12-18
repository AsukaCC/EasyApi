use super::{
    Error, INVALID, MISSING, Result,
    config::{Config, Patch, canonical_ids},
};
use crate::{
    Store,
    auth::{
        self,
        scoped::{AdminCredential, ScopedPermission},
    },
    usage_history::{ListParams, list_pagination},
};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Sqlite, SqliteConnection, Transaction};

#[derive(sqlx::FromRow)]
struct Channel {
    id: String,
    name: String,
    description: String,
    status: String,
    config: String,
    created_us: i64,
    updated_us: i64,
    groups: String,
}
const COLUMNS: &str = "c.*, (SELECT json_group_array(group_id ORDER BY group_id) FROM model_channel_groups g WHERE g.channel_id=c.id) AS groups";
impl Channel {
    fn config(&self) -> Result<Config> {
        serde_json::from_str(&self.config).map_err(|_| auth::Error::Unavailable.into())
    }
    fn group_ids(&self) -> Result<Vec<String>> {
        serde_json::from_str(&self.groups).map_err(|_| auth::Error::Unavailable.into())
    }
    fn response(self) -> Result<Value> {
        let mut v = self.config()?.response();
        let ts = |us| {
            DateTime::from_timestamp_micros(us)
                .map(|t| t.format("%Y-%m-%dT%H:%M:%SZ").to_string())
                .ok_or(auth::Error::Unavailable)
        };
        let base = json!({"id":self.id,"name":self.name,"description":self.description,"status":self.status,
            "created_at":ts(self.created_us)?,"updated_at":ts(self.updated_us)?,"group_ids":self.group_ids()?});
        v.as_object_mut()
            .unwrap()
            .extend(base.as_object().unwrap().clone());
        Ok(v)
    }
}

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

async fn load(db: &mut SqliteConnection, id: &str) -> Result<Channel> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM model_channels c WHERE c.id=?"
    ))
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(MISSING)
}
pub async fn detail(store: &Store, actor: &AdminCredential, id: &str) -> Result<Value> {
    let mut tx = begin(store, actor, false).await?;
    let v = load(&mut tx, id).await?.response()?;
    tx.commit().await?;
    Ok(v)
}
pub async fn remove(store: &Store, actor: &AdminCredential, id: &str) -> Result<()> {
    let mut tx = begin(store, actor, true).await?;
    if sqlx::query("DELETE FROM model_channels WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Err(MISSING);
    }
    tx.commit().await?;
    Ok(())
}
pub async fn list(store: &Store, actor: &AdminCredential, p: &ListParams<'_>) -> Result<Value> {
    let mut tx = begin(store, actor, false).await?;
    let (page, size) = list_pagination(p, 1000);
    let search = p.raw("search").trim();
    let term = search
        .get(..search.len().min(100))
        .ok_or(auth::Error::Unavailable)?;
    let filter = (!term.is_empty()).then(|| format!("(?i){}", regex::escape(term)));
    let status = p.raw("status");
    let asc = !p
        .get("sort_order")
        .unwrap_or("desc")
        .trim()
        .eq_ignore_ascii_case("desc");
    let (column, asc) = match p
        .get("sort_by")
        .unwrap_or("created_at")
        .trim()
        .to_lowercase()
        .as_str()
    {
        "name" => ("c.name", asc),
        "id" => ("c.id", asc),
        "status" => ("c.status", asc),
        "created_at" => ("c.created_us", asc),
        _ => ("c.id", true),
    };
    let dir = if asc { "ASC" } else { "DESC" };
    let from = "FROM model_channels c WHERE (?1='' OR c.status=?1) AND (?2 IS NULL OR c.name REGEXP ?2 OR c.description REGEXP ?2)";
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) {from}"))
        .bind(status)
        .bind(&filter)
        .fetch_one(&mut *tx)
        .await?;
    let rows: Vec<Channel> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} {from} ORDER BY {column} {dir},c.id {dir} LIMIT ?3 OFFSET ?4"
    ))
    .bind(status)
    .bind(&filter)
    .bind(size)
    .bind((page - 1) * size)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let items = rows
        .into_iter()
        .map(Channel::response)
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":1.max((total+size-1)/size)}),
    )
}
pub async fn save(
    store: &Store,
    actor: &AdminCredential,
    id: Option<String>,
    mut p: Patch,
) -> Result<Value> {
    let mut tx = begin(store, actor, true).await?;
    let current = match &id {
        Some(id) => Some(load(&mut tx, id).await?),
        None => None,
    };
    let name = p
        .name
        .take()
        .filter(|s| !s.is_empty())
        .or_else(|| current.as_ref().map(|v| v.name.clone()))
        .ok_or(INVALID)?;
    if name.chars().count() > 100 {
        return Err(INVALID);
    }
    let description = p
        .description
        .take()
        .or_else(|| current.as_ref().map(|v| v.description.clone()))
        .unwrap_or_default();
    let status = if let Some(c) = &current {
        p.status
            .take()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| c.status.clone())
    } else {
        "active".into()
    };
    if !matches!(status.as_str(), "active" | "disabled") {
        return Err(INVALID);
    }
    let id = id.unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
    let duplicate: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM model_channels WHERE name=? AND id!=?)")
            .bind(&name)
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
    if duplicate {
        return Err(Error::Http(
            StatusCode::CONFLICT,
            "CHANNEL_EXISTS",
            "channel name already exists",
        ));
    }
    let groups = match p.group_ids.take() {
        Some(ids) => {
            let ids = canonical_ids(ids)?;
            let invalid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM json_each(?) j WHERE NOT EXISTS (SELECT 1 FROM managed_groups g WHERE g.id=j.value AND g.deleted_at IS NULL))").bind(json!(ids).to_string()).fetch_one(&mut *tx).await?;
            if invalid {
                return Err(INVALID);
            }
            ids
        }
        None => current
            .as_ref()
            .map(Channel::group_ids)
            .transpose()?
            .unwrap_or_default(),
    };
    let group_list = json!(groups).to_string();
    let conflict:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM json_each(?) j JOIN model_channel_groups g ON g.group_id=j.value WHERE channel_id!=?)").bind(&group_list).bind(&id).fetch_one(&mut *tx).await?;
    if conflict {
        return Err(Error::Http(
            StatusCode::CONFLICT,
            "GROUP_ALREADY_IN_CHANNEL",
            "one or more groups already belong to another channel",
        ));
    }
    let mut config = current
        .as_ref()
        .map(Channel::config)
        .transpose()?
        .unwrap_or_default();
    config.apply(p)?;
    if status == "active" && !groups.is_empty() && config.needs_runtime() {
        return Err(Error::Http(
            StatusCode::NOT_IMPLEMENTED,
            "CHANNEL_POLICY_UNSUPPORTED",
            "This channel policy cannot serve bound groups yet",
        ));
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let encoded = serde_json::to_string(&config).map_err(|_| auth::Error::Unavailable)?;
    sqlx::query("INSERT INTO model_channels(id,name,description,status,config,created_us,updated_us) VALUES (?1,?2,?3,?4,?5,?6,?6) ON CONFLICT(id) DO UPDATE SET name=excluded.name,description=excluded.description,status=excluded.status,config=excluded.config,updated_us=excluded.updated_us")
        .bind(&id).bind(name).bind(description).bind(status).bind(encoded).bind(now).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM model_channel_groups WHERE channel_id=?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO model_channel_groups(group_id,channel_id) SELECT value,? FROM json_each(?)",
    )
    .bind(&id)
    .bind(group_list)
    .execute(&mut *tx)
    .await?;
    let v = load(&mut tx, &id).await?.response()?;
    tx.commit().await?;
    Ok(v)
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

#[derive(Default, sqlx::FromRow)]
pub(crate) struct MessagesFeatures {
    pub web_search: bool,
    pub bedrock_cc: bool,
}

pub(crate) async fn messages_features(
    db: &mut SqliteConnection,
    group: Option<&str>,
) -> std::result::Result<MessagesFeatures, sqlx::Error> {
    let Some(group) = group else {
        return Ok(MessagesFeatures::default());
    };
    let features = sqlx::query_as("SELECT
        json_type(c.config,'$.features_config.web_search_emulation.anthropic') IS 'true' AS web_search,
        json_type(c.config,'$.features_config.bedrock_cc_compat') IS 'true' AS bedrock_cc
        FROM model_channel_groups g JOIN model_channels c ON c.id=g.channel_id
        WHERE g.group_id=? AND c.status='active'")
        .bind(group).fetch_optional(db).await?;
    Ok(features.unwrap_or_default())
}
