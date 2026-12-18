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
        let config = serde_json::from_str(&self.config)?;
        let mut v = self.display(config, "", None)?;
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
const GROUPS: &str = r#"SELECT * FROM (SELECT g.*, s.daily_usage,s.weekly_usage,s.monthly_usage,
        ((g.subscription_type='subscription' AND s.id IS NOT NULL) OR
        (g.subscription_type='standard' AND (g.is_exclusive=0 OR EXISTS
         (SELECT 1 FROM user_allowed_groups a WHERE a.user_id=?1 AND a.group_id=g.id)))) AS available
    FROM managed_groups g
    LEFT JOIN user_subscriptions s ON s.user_id=?1 AND s.group_id=g.id AND s.deleted_at IS NULL AND s.status='active' AND s.expires_at_us>?2
    WHERE g.status='active' AND g.deleted_at IS NULL)
    WHERE ?3 OR available ORDER BY sort_order,id"#;

pub(super) async fn offers(store: &Store, owner: &str, zone: chrono_tz::Tz) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    let now: DateTime<Utc> = SystemTime::now().into();
    let us = now.timestamp_micros();
    let (configured, seven, level) =
        match rates::profile(&mut tx, owner, now.with_timezone(&zone)).await {
            Ok(p) => (true, p.spend7, p.level),
            Err(Error::Levels) => (
                false,
                rates::spend(&mut tx, owner, now.with_timezone(&zone), 7)
                    .await?
                    .0,
                10_000,
            ),
            Err(err) => return Err(err),
        };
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
            } else if !configured {
                "level_required"
            } else if !rule.meets_threshold(seven)? {
                "below_threshold"
            } else if active.exhausted(used) {
                "quota_exhausted"
            } else {
                "participating"
            };
            let rank = (status != "participating", active.factor_e8(level), &rule.id);
            if best.get(&rule.model).is_none_or(|(prior, _)| rank < *prior) {
                let mut offer = json!({"group_id":group.id,"group_name":group.name,"rule_id":rule.id,"rule_name":rule.name,"apply_user_multiplier":rule.apply_user_multiplier,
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

pub(super) async fn dashboard(store: &Store, owner: &str, zone: chrono_tz::Tz) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    let now: DateTime<Utc> = SystemTime::now().into();
    let profile = rates::profile(&mut tx, owner, now.with_timezone(&zone)).await?;
    let name: String = sqlx::query_scalar("SELECT name FROM user_level_rules WHERE id=?")
        .bind(&profile.rule)
        .fetch_one(&mut *tx)
        .await?;
    let tiers = crate::user_directory::read_tiers(&mut tx, &profile.rule)
        .await
        .map_err(|_| Error::Data)?;
    let current = tiers
        .iter()
        .find(|t| t["sort_order"].as_i64() == Some(profile.order))
        .ok_or(Error::Levels)?;
    let level_rate = number(profile.level.into(), 4);
    let local = now.with_timezone(&zone);
    let rule = json!({"rule_id":profile.rule,"rule_name":name,"window_days":profile.days,"enabled":true,
        "spend":number(profile.spend,8),"window_from":rates::spend_since(local, profile.days as u64),"calculated_at":local,
        "current_tier_id":current["id"],"current_tier_name":current["name"],"current_tier_order":profile.order,
        "min_spend":current["min_spend"],"default_multiplier":level_rate,"tiers":tiers});
    let mut result = json!({"user_id":owner,"level":profile.order+1,"configured":true,
        "usage_7d":number(profile.spend7,8),"window_hours":168,"window_from":rates::profile_since(local, profile.days),"calculated_at":local,
        "rules":[rule],"current_tier_ids":[current["id"]],"user_level_multiplier":level_rate,"l2_min_spend":0,"l3_min_spend":0});
    let rows: Vec<Row> = sqlx::query_as(GROUPS)
        .bind(owner)
        .bind(now.timestamp_micros())
        .bind(false)
        .fetch_all(&mut *tx)
        .await?;
    let mut best: Option<(i128, String, String)> = None;
    let mut lowest_group: Option<i64> = None;
    for row in rows {
        let config: Config = serde_json::from_str(&row.config)?;
        if !row.rankable(&config)? {
            continue;
        }
        let coefficient = profile
            .coefficient(&mut tx, owner, &row.id, &config.dynamic_rate_rules, now)
            .await?;
        let effective = i128::from(row.rate_units) * coefficient;
        lowest_group = Some(lowest_group.map_or(row.rate_units, |old| old.min(row.rate_units)));
        if best
            .as_ref()
            .is_none_or(|(rate, id, _)| (effective, &row.id) < (*rate, id))
        {
            best = Some((effective, row.id, row.name));
        }
    }
    if let (Some(group), Some((effective, _, name))) = (lowest_group, best) {
        result["group_rule_multiplier"] = json!(number(group.into(), 4));
        result["level_multiplier"] =
            json!(number(i128::from(group) * i128::from(profile.level), 8));
        result["effective_multiplier"] = json!(number(effective, 12));
        result["effective_source"] = json!("group_times_level");
        if !name.is_empty() {
            result["multiplier_group"] = json!(name);
        }
    }
    tx.commit().await?;
    Ok(result)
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
