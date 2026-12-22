use super::{
    Error, Result,
    dto::Config,
    fixed::{number, units},
    locale::{Text, translation},
    rates,
};
use crate::Store;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::SystemTime};

pub(super) async fn record_change(db: &mut sqlx::SqliteConnection, id: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO group_scheduler_events(group_id,event_type,dedup_key) VALUES(?1,'group_changed',?1)
         ON CONFLICT(dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING",
    ).bind(id).execute(db).await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
pub(super) struct Row {
    id: String,
    name: String,
    description: String,
    platform: String,
    is_exclusive: bool,
    status: String,
    subscription_type: String,
    rate_units: i64,
    i18n: String,
    config: String,
    created_at: String,
    updated_at: String,
    daily_usage: Option<String>,
    weekly_usage: Option<String>,
    monthly_usage: Option<String>,
}
impl Row {
    pub(super) fn operator_base(self) -> Result<Value> {
        let i18n: BTreeMap<String, Text> = serde_json::from_str(&self.i18n)?;
        let mut config: Config = serde_json::from_str(&self.config)?;
        let color = config.color.take();
        let mut v = self.display(config, "", None)?;
        if let Some(color) = color {
            v["color"] = color.into();
        }
        if !i18n.is_empty() {
            v["i18n"] = json!(i18n);
        }
        Ok(v)
    }
    fn rankable(&self, c: &Config) -> Result<bool> {
        if self.subscription_type != "subscription" {
            return Ok(true);
        }
        for (limit, used) in [
            (&c.daily_limit_usd, &self.daily_usage),
            (&c.weekly_limit_usd, &self.weekly_usage),
            (&c.monthly_limit_usd, &self.monthly_usage),
        ] {
            if let Some(limit) = limit {
                let cap = units(limit.as_str(), 8)?;
                if cap > 0 && units(used.as_deref().ok_or(Error::Data)?, 10)? > cap * 100 {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
    fn display(self, mut c: Config, lang: &str, effective: Option<i128>) -> Result<Value> {
        let translations: BTreeMap<String, Text> = serde_json::from_str(&self.i18n)?;
        let t = translation(lang, &translations);
        let name = t
            .map(|t| t.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.name);
        let description = t
            .map(|t| t.description.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.description);
        let mut data = json!({"id":self.id,"name":name,"description":description,"platform":self.platform,"is_exclusive":self.is_exclusive,"status":self.status,"subscription_type":self.subscription_type,"rate_multiplier":number(self.rate_units.into(),4),"daily_limit_points":c.daily_limit_usd,"weekly_limit_points":c.weekly_limit_usd,"monthly_limit_points":c.monthly_limit_usd,"created_at":self.created_at,"updated_at":self.updated_at});
        if let Some(e) = effective {
            data["effective_rate_multiplier"] = json!(number(e, 12));
        }
        for rule in &mut c.dynamic_rate_rules {
            rule.project_legacy();
        }
        let config = serde_json::to_value(c)?;
        data.as_object_mut()
            .ok_or(Error::Data)?
            .extend(config.as_object().ok_or(Error::Data)?.clone());
        Ok(data)
    }
}
const GROUPS: &str = r#"SELECT * FROM (SELECT g.*,
    NULL AS daily_usage, NULL AS weekly_usage, NULL AS monthly_usage,
    (g.is_exclusive=0 OR EXISTS (SELECT 1 FROM user_allowed_groups a
        WHERE a.user_id=?1 AND a.group_id=g.id)) AS available
    FROM managed_groups g
    WHERE g.subscription_type='standard' AND g.status='active' AND g.deleted_at IS NULL)
    WHERE ?3 OR available ORDER BY sort_order,id"#;

pub(super) async fn offers(store: &Store, owner: &str, zone: chrono_tz::Tz) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    let now: DateTime<Utc> = SystemTime::now().into();
    let us = now.timestamp_micros();
    let seven = rates::profile(&mut tx, owner, now.with_timezone(&zone)).await?.spend7;
    let groups: Vec<Row> = sqlx::query_as(GROUPS)
        .bind(owner)
        .bind(us)
        .bind(false)
        .fetch_all(&mut *tx)
        .await?;
    let mut offers = Vec::new();
    for group in groups {
        let config: Config = serde_json::from_str(&group.config)?;
        if config.dynamic_rate_rules.is_empty() {
            continue;
        }
        let group_status = if !group.rankable(&config)? {
            "subscription_limited"
        } else {
            "participating"
        };
        let mut best = BTreeMap::new();
        for rule in &config.dynamic_rate_rules {
            let Some(active) = rule.active(now)? else {
                continue;
            };
            let used = active.used(&mut tx, owner, &group.id, &rule.id).await?;
            let status = if group_status != "participating" {
                group_status
            } else if !rule.meets_threshold(seven)? {
                "below_threshold"
            } else if active.exhausted(used) {
                "quota_exhausted"
            } else {
                "participating"
            };
            let rank = (status != "participating", active.coefficient, &rule.id);
            if best.get(&rule.model).is_none_or(|(prior, _)| rank < *prior) {
                let mut offer = json!({"group_id":group.id,"group_name":group.name,"rule_id":rule.id,"rule_name":rule.name,
                    "start_at":active.start,"end_at":active.end,"discount_coefficient":number(active.coefficient,4),
                    "activation_spend":rule.activation_spend,"usage_7d":number(seven,8),"personal_quota_amount":rule.personal_quota().cloned().unwrap_or_else(|| 0.into()),
                    "personal_used_amount":number(used,8),"status":status});
                if !rule.model.is_empty() {
                    offer["model"] = json!(rule.model);
                }
                best.insert(&rule.model, (rank, offer));
            }
        }
        offers.extend(best.into_values().map(|(_, offer)| offer));
    }
    tx.commit().await?;
    Ok(Value::Array(offers))
}

pub(crate) async fn key_group(
    conn: &mut sqlx::SqliteConnection,
    id: &str,
    lang: &str,
) -> Result<Option<Value>> {
    let row:Option<Row>=sqlx::query_as("SELECT g.*, NULL AS daily_usage,NULL AS weekly_usage,NULL AS monthly_usage FROM groups g WHERE id=? AND deleted_at IS NULL").bind(id).fetch_optional(conn).await?;
    row.map(|r| {
        let config = serde_json::from_str(&r.config)?;
        r.display(config, lang, None)
    })
    .transpose()
}

async fn group_rows(db: &mut sqlx::SqliteConnection, ids: &str) -> Result<Vec<Row>> {
    Ok(sqlx::query_as("SELECT g.*,NULL AS daily_usage,NULL AS weekly_usage,NULL AS monthly_usage FROM groups g WHERE id IN (SELECT value FROM json_each(?)) AND deleted_at IS NULL").bind(ids).fetch_all(db).await?)
}

pub(crate) async fn member_groups(
    db: &mut sqlx::SqliteConnection,
    ids: &str,
    lang: &str,
) -> Result<std::collections::HashMap<String, Value>> {
    group_rows(db, ids)
        .await?
        .into_iter()
        .map(|r| {
            let config = serde_json::from_str(&r.config)?;
            Ok((r.id.clone(), r.display(config, lang, None)?))
        })
        .collect()
}

pub(crate) async fn subscription_groups(
    db: &mut sqlx::SqliteConnection,
    ids: &str,
) -> Result<std::collections::HashMap<String, Value>> {
    group_rows(db, ids)
        .await?
        .into_iter()
        .map(|r| Ok((r.id.clone(), r.operator_base()?)))
        .collect()
}

pub(super) async fn read(
    store: &Store,
    owner: &str,
    lang: Option<&str>,
    zone: chrono_tz::Tz,
) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    let now: DateTime<Utc> = SystemTime::now().into();
    let rows: Vec<Row> = sqlx::query_as(GROUPS)
        .bind(owner)
        .bind(now.timestamp_micros())
        .bind(lang.is_none())
        .fetch_all(&mut *tx)
        .await?;
    if rows.is_empty() && lang.is_some() {
        return Ok(json!([]));
    }
    let profile = rates::profile(&mut tx, owner, now.with_timezone(&zone)).await?;
    let mut list = Vec::new();
    let mut rates = BTreeMap::new();
    for row in rows {
        let config: Config = serde_json::from_str(&row.config)?;
        if let Some(lang) = lang {
            let effective = if row.rankable(&config)? {
                Some(
                    i128::from(row.rate_units)
                        * profile
                            .coefficient(&mut tx, owner, &row.id, &config.dynamic_rate_rules, now)
                            .await?,
                )
            } else {
                None
            };
            list.push(row.display(config, lang, effective)?);
        } else {
            let coeff = profile
                .coefficient(&mut tx, owner, &row.id, &config.dynamic_rate_rules, now)
                .await?;
            rates.insert(row.id, number(coeff, 8));
        }
    }
    tx.commit().await?;
    Ok(if lang.is_some() {
        json!(list)
    } else {
        json!(rates)
    })
}

pub(crate) async fn available_channel_groups(
    db: &mut sqlx::SqliteConnection,
    owner: &str,
    lang: &str,
) -> Result<BTreeMap<String, Vec<Value>>> {
    let query = format!(
        "SELECT cg.channel_id,g.* FROM ({GROUPS}) g
        JOIN model_channel_groups cg ON cg.group_id=g.id
        JOIN model_channels c ON c.id=cg.channel_id WHERE c.status='active'
        ORDER BY g.name,g.id"
    );
    #[derive(sqlx::FromRow)]
    struct Bound {
        channel_id: String,
        #[sqlx(flatten)]
        group: Row,
    }
    let rows: Vec<Bound> = sqlx::query_as(&query)
        .bind(owner)
        .bind(DateTime::<Utc>::from(SystemTime::now()).timestamp_micros())
        .bind(false)
        .fetch_all(db)
        .await?;
    let mut out = BTreeMap::<String, Vec<Value>>::new();
    for Bound {
        channel_id,
        group: g,
    } in rows
    {
        let labels: BTreeMap<String, Text> = serde_json::from_str(&g.i18n)?;
        let c: Config = serde_json::from_str(&g.config)?;
        let name = translation(lang, &labels)
            .map(|v| v.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&g.name);
        out.entry(channel_id).or_default().push(json!({
            "id":g.id,"name":name,"platform":g.platform,"subscription_type":g.subscription_type,
            "rate_multiplier":number(g.rate_units.into(),4),"is_exclusive":g.is_exclusive,
            "peak_rate_enabled":c.peak_rate_enabled,"peak_start":c.peak_start,"peak_end":c.peak_end,
            "peak_rate_multiplier":c.peak_rate_multiplier
        }));
    }
    Ok(out)
}
