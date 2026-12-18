use super::{Error, Result, rules};
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sqlx::{Row, SqliteConnection};
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
pub(super) struct Input {
    id: Option<String>,
    name: String,
    #[serde(default)]
    sort_order: i32,
    min_spend: Option<Number>,
    default_multiplier: Option<Number>,
}
struct Tier {
    id: String,
    name: String,
    order: i32,
    spend: i128,
    rate_e8: i128,
}

// Quantize at the upstream service scale without expanding exponent notation or
// passing through a float. Track the discarded tail for pre-rounding bounds.
fn scaled8(n: &Number) -> Result<(i128, bool, bool)> {
    let (mantissa, exp) =
        n.as_str()
            .split_once(['E', 'e'])
            .map_or(Ok((n.as_str(), 0_i64)), |(m, e)| {
                e.parse::<i64>()
                    .map(|e| (m, e))
                    .map_err(|_| Error::InvalidLevelRule)
            })?;
    let raw = mantissa.trim_start_matches('-');
    let (whole, frac) = raw.split_once('.').unwrap_or((raw, ""));
    let digits = format!("{whole}{frac}");
    let significant = digits.trim_start_matches('0');
    if significant.is_empty() {
        return Ok((0, false, false));
    }
    if mantissa.starts_with('-') {
        return Err(Error::InvalidLevelRule);
    }
    let pos = (significant.len() as i128) - (frac.len() as i128) + i128::from(exp) + 8;
    if pos < 0 {
        return Ok((0, true, false));
    }
    if pos > 20 {
        return Err(Error::InvalidLevelRule);
    }
    let pos = pos as usize;
    let (kept, tail) = significant.split_at(pos.min(significant.len()));
    let floor = kept
        .bytes()
        .fold(0i128, |v, b| v * 10 + i128::from(b - b'0'))
        * 10i128.pow((pos - kept.len()) as u32);
    Ok((
        floor,
        tail.bytes().any(|b| b != b'0'),
        tail.as_bytes().first().is_some_and(|b| *b >= b'5'),
    ))
}
fn normalize(input: Vec<Input>, base: &str) -> Result<Vec<Tier>> {
    let mut tiers = Vec::with_capacity(input.len());
    let mut ids = HashSet::new();
    let mut effective_ids = HashSet::new();
    let mut orders = HashSet::new();
    for item in input {
        let name = super::rules::name(&item.name)?.to_owned();
        let id = match item
            .id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            Some(id) => super::rule_id(id)?,
            None => uuid::Uuid::now_v7().to_string(),
        };
        if !ids.insert(id.clone()) {
            return Err(Error::InvalidLevelRule);
        }
        let id = if item.sort_order == 0 {
            base.to_owned()
        } else {
            id
        };
        if item.sort_order < 0
            || !orders.insert(item.sort_order)
            || !effective_ids.insert(id.clone())
        {
            return Err(Error::InvalidLevelRule);
        }
        let (floor, _, up) = scaled8(&item.min_spend.unwrap_or_else(|| Number::from(0)))?;
        let spend = floor + i128::from(up);
        if spend >= 10i128.pow(20) {
            return Err(Error::InvalidLevelRule);
        }
        let (floor, tail, up) =
            scaled8(&item.default_multiplier.unwrap_or_else(|| Number::from(1)))?;
        if !(1_000_000..=10_000_000_000).contains(&floor) || (floor == 10_000_000_000 && tail) {
            return Err(Error::InvalidLevelRule);
        }
        // The Go service rounds to eight places first, PostgreSQL NUMERIC(10,4) then rounds again.
        let rate_e8 = floor + i128::from(up);
        tiers.push(Tier {
            id,
            name,
            order: item.sort_order,
            spend,
            rate_e8,
        });
    }
    tiers.sort_by_key(|t| t.order);
    if tiers.first().is_none_or(|t| t.order != 0 || t.spend != 0)
        || tiers.windows(2).any(|p| p[0].spend >= p[1].spend)
    {
        return Err(Error::InvalidLevelRule);
    }
    Ok(tiers)
}
fn project(row: &sqlx::sqlite::SqliteRow) -> Result<Value> {
    let spend = row
        .try_get::<&str, _>("min_spend")?
        .parse::<Number>()
        .map_err(|_| Error::LevelData)?;
    let mut tier = json!({
        "id":row.try_get::<&str,_>("id")?, "rule_id":row.try_get::<&str,_>("rule_id")?,
        "name":row.try_get::<&str,_>("name")?, "sort_order":row.try_get::<i64,_>("sort_order")?,
        "min_spend":spend, "created_at":row.try_get::<Option<&str>,_>("created_at")?,
        "updated_at":row.try_get::<Option<&str>,_>("updated_at")?
    });
    if let Some(rate) = row.try_get::<Option<i64>, _>("multiplier_units")? {
        tier["default_multiplier"] = json!(crate::groups::point_number(rate.into(), 4));
    }
    Ok(tier)
}

pub(crate) async fn read(db: &mut SqliteConnection, id: &str) -> Result<Vec<Value>> {
    let rows = sqlx::query("SELECT * FROM user_level_tiers WHERE rule_id=? ORDER BY sort_order,id")
        .bind(id)
        .fetch_all(db)
        .await?;
    rows.iter().map(project).collect()
}

pub(super) async fn grouped(
    db: &mut SqliteConnection,
    ids: &str,
) -> Result<HashMap<String, Vec<Value>>> {
    let rows = sqlx::query(
        "SELECT * FROM user_level_tiers WHERE rule_id IN (SELECT value FROM json_each(?))
        ORDER BY rule_id,sort_order,id",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let mut tiers: HashMap<String, Vec<Value>> = HashMap::new();
    for row in rows {
        tiers
            .entry(row.try_get("rule_id")?)
            .or_default()
            .push(project(&row)?);
    }
    Ok(tiers)
}
pub(super) async fn replace(
    db: &mut SqliteConnection,
    rule: &str,
    input: Vec<Input>,
    now: &str,
) -> Result<Vec<Value>> {
    let existing = sqlx::query_as::<_, (String, i64)>(
        "SELECT id,sort_order FROM user_level_tiers WHERE rule_id=?",
    )
    .bind(rule)
    .fetch_all(&mut *db)
    .await?;
    let base = &existing
        .iter()
        .find(|(_, order)| *order == 0)
        .ok_or(Error::LevelData)?
        .0;
    let tiers = normalize(input, base)?;
    let ids: HashSet<_> = tiers.iter().map(|t| &t.id).collect();
    let id_list = json!(ids).to_string();
    let foreign:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_level_tiers WHERE id IN (SELECT value FROM json_each(?)) AND rule_id<>?)").bind(&id_list).bind(rule).fetch_one(&mut *db).await?;
    if foreign {
        return Err(Error::InvalidLevelRule);
    }
    if existing.iter().any(|(id, _)| !ids.contains(id)) {
        rules::check_reference_source(db).await?;
        let used:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM level_tier_references WHERE tier_id IN (SELECT id FROM user_level_tiers WHERE rule_id=? AND id NOT IN (SELECT value FROM json_each(?))))").bind(rule).bind(&id_list).fetch_one(&mut *db).await?;
        if used {
            return Err(Error::LevelRuleReferenced);
        }
    }
    // Reinsert after all reference checks so two tiers can exchange sort positions.
    sqlx::query("DELETE FROM user_level_tiers WHERE rule_id=?")
        .bind(rule)
        .execute(&mut *db)
        .await?;
    let mut result = Vec::with_capacity(tiers.len());
    for tier in tiers {
        let rate_e4 = ((tier.rate_e8 + 5000) / 10_000) as i64;
        let row = sqlx::query("INSERT INTO user_level_tiers(id,rule_id,name,sort_order,min_spend,multiplier_units,created_at,updated_at)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?7) RETURNING *")
            .bind(tier.id).bind(rule).bind(tier.name).bind(tier.order)
            .bind(crate::groups::point_number(tier.spend,8).to_string()).bind(rate_e4)
            .bind(now).fetch_one(&mut *db).await?;
        let mut response = project(&row)?;
        // The update reply carries the service value. Later reads see NUMERIC(10,4).
        response["default_multiplier"] = json!(crate::groups::point_number(tier.rate_e8, 8));
        result.push(response);
    }
    Ok(result)
}
