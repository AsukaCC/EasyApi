use super::{Error, Result, read_tiers};
use crate::groups::{point_number, point_units};
use crate::groups::{profile_since, spend_since};
use chrono::DateTime;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::HashMap;

pub(super) async fn read(
    db: &mut SqliteConnection,
    ids: &[String],
    now: DateTime<chrono_tz::Tz>,
) -> Result<Vec<Value>> {
    let requested = json!(ids).to_string();
    let assignments: Vec<(String, String, String, i64)> = sqlx::query_as(
        "SELECT a.user_id,r.id,r.name,r.window_days FROM json_each(?) j
         JOIN user_level_assignments a ON a.user_id=j.value
         JOIN user_level_rules r ON r.id=a.rule_id AND r.enabled=1 ORDER BY j.key",
    )
    .bind(&requested)
    .fetch_all(&mut *db)
    .await?;
    if assignments.len() != ids.len() {
        return Err(Error::LevelData);
    }
    let mut totals = HashMap::<String, (i128, i128)>::new();
    let week_start = spend_since(now, 7).timestamp_micros();
    let mut events = sqlx::query_as::<_,(String,i64,String)>(
        "SELECT e.user_id,e.at_us,e.actual_cost FROM json_each(?1) j
         JOIN user_level_assignments a ON a.user_id=j.value JOIN user_level_rules r ON r.id=a.rule_id
         JOIN usage_cost_events e ON e.user_id=a.user_id
          AND e.at_us>=CASE r.window_days WHEN 7 THEN ?3 WHEN 14 THEN ?4 WHEN 30 THEN ?5 END AND e.at_us<?2"
    ).bind(&requested).bind(now.timestamp_micros()).bind(week_start)
        .bind(spend_since(now, 14).timestamp_micros()).bind(spend_since(now, 30).timestamp_micros()).fetch(&mut *db);
    while let Some((id, at, cost)) = events.try_next().await? {
        let amount = point_units(&cost, 10).map_err(|_| Error::LevelData)?;
        if amount > 0 {
            let (week, window) = totals.entry(id).or_default();
            *window = window.checked_add(amount).ok_or(Error::LevelData)?;
            if at >= week_start {
                *week = week.checked_add(amount).ok_or(Error::LevelData)?;
            }
        }
    }
    drop(events);
    let rounded = |v: i128| v.checked_add(50).map(|n| n / 100).ok_or(Error::LevelData);
    let mut tiers_by_rule = HashMap::new();
    let mut output = Vec::with_capacity(ids.len());
    for (owner, rule, name, days) in assignments {
        let (week, spend) = totals.remove(&owner).unwrap_or_default();
        let spend = rounded(spend)?;
        let tiers = match tiers_by_rule.entry(rule.clone()) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(read_tiers(db, &rule).await?)
            }
        };
        let mut current = None;
        let mut threshold = 0;
        for tier in tiers.iter() {
            let min = point_units(
                tier["min_spend"]
                    .as_number()
                    .ok_or(Error::LevelData)?
                    .as_str(),
                8,
            )
            .map_err(|_| Error::LevelData)?;
            if (tier["sort_order"] == 0 || spend >= min) && min >= threshold {
                threshold = min;
                current = Some(tier);
            }
        }
        let mut entry = json!({"rule_id":rule,"rule_name":name,"window_days":days,"enabled":true,
            "spend":point_number(spend,8),"calculated_at":now,"window_from":spend_since(now,days as u64),
            "current_tier_order":0,"min_spend":0});
        if !tiers.is_empty() {
            entry["tiers"] = json!(tiers);
        }
        let mut profile = json!({"user_id":owner,"usage_7d":point_number(rounded(week)?,8),
            "window_from":profile_since(now,days),"calculated_at":now,"configured":current.is_some(),"level":0,"current_tier_ids":[]});
        if let Some(tier) = current {
            let order = tier["sort_order"].as_i64().ok_or(Error::LevelData)?;
            let rate = tier.get("default_multiplier").cloned().unwrap_or(json!(1));
            entry["default_multiplier"] = rate.clone();
            entry["current_tier_id"] = tier["id"].clone();
            entry["current_tier_name"] = tier["name"].clone();
            entry["current_tier_order"] = json!(order);
            entry["min_spend"] = tier["min_spend"].clone();
            profile["level"] = json!(order.checked_add(1).ok_or(Error::LevelData)?);
            profile["user_level_multiplier"] = rate;
            profile["current_tier_ids"] = json!([tier["id"]]);
        }
        profile["rules"] = json!([entry]);
        output.push(profile);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[tokio::test]
    async fn batch_profiles_and_gateway_use_local_spend_windows() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap();
        let mut db = store.0.acquire().await.unwrap();
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('u','level@example.test','unused','user')")
            .execute(&mut *db).await.unwrap();
        sqlx::query(
            "INSERT INTO user_level_tiers(id,rule_id,name,sort_order,min_spend,multiplier_units)
            SELECT 'earned',id,'Earned',1,'30',8000 FROM user_level_rules",
        )
        .execute(&mut *db)
        .await
        .unwrap();
        let group: String = sqlx::query_scalar("SELECT id FROM groups")
            .fetch_one(&mut *db)
            .await
            .unwrap();
        let config = json!({"dynamic_rate_rules":[{"id":"discount","enabled":true,
            "activation_spend":24,"multiplier":0.5,"start_at":"2025-01-01T00:00:00Z","end_at":"2026-01-01T00:00:00Z"}]});
        sqlx::query("UPDATE groups SET platform='openai',config=?")
            .bind(config.to_string())
            .execute(&mut *db)
            .await
            .unwrap();
        let zone = chrono_tz::America::New_York;
        for (month, day, week_month, week_day, rule_month, rule_day, elapsed_week_hours) in
            [(3, 10, 3, 3, 2, 24, 167), (11, 3, 10, 27, 10, 20, 169)]
        {
            let noon = |month, day| {
                zone.with_ymd_and_hms(2025, month, day, 12, 0, 0)
                    .single()
                    .unwrap()
            };
            let now = noon(month, day);
            let week = noon(week_month, week_day);
            let rule = noon(rule_month, rule_day);
            assert_eq!((now - week).num_hours(), elapsed_week_hours);
            sqlx::query("DELETE FROM usage_cost_events")
                .execute(&mut *db)
                .await
                .unwrap();
            let since = rule.timestamp_micros();
            let seven = week.timestamp_micros();
            let end = now.timestamp_micros();
            for (at, cost) in [
                (since - 1, "1"),
                (since, "2"),
                (seven - 1, "4"),
                (seven, "8"),
                (end - 1, "16"),
                (end, "32"),
            ] {
                sqlx::query("INSERT INTO usage_cost_events VALUES(?,'u',?,?)")
                    .bind(at.to_string())
                    .bind(at)
                    .bind(cost)
                    .execute(&mut *db)
                    .await
                    .unwrap();
            }
            let month_start = if month == 3 { noon(2, 8) } else { noon(10, 4) };
            for (days, spend, tier, level_rate, expected_start) in [
                (7, 24, 1, 10000, week),
                (14, 30, 2, 8000, rule),
                (30, 31, 2, 8000, month_start),
            ] {
                sqlx::query("UPDATE user_level_rules SET window_days=?")
                    .bind(days)
                    .execute(&mut *db)
                    .await
                    .unwrap();
                let rows = read(&mut db, &["u".into()], now).await.unwrap_or_else(|_| {
                    panic!("profile unavailable at {now} with a {days}-day rule")
                });
                let profile = &rows[0];
                assert_eq!(profile["usage_7d"], 24);
                assert_eq!(profile["rules"][0]["spend"], spend);
                assert_eq!(profile["level"], tier);
                assert_eq!(profile["rules"][0]["window_from"], json!(expected_start));
                assert_eq!(
                    profile["window_from"],
                    json!(if days == 7 {
                        week
                    } else {
                        now - chrono::Duration::hours(168)
                    })
                );
                let price = crate::groups::rate_plan(&mut db, "u", &group, now, true)
                    .await
                    .unwrap();
                assert_eq!(price.level_e4, level_rate);
                assert_eq!(price.discount.unwrap().rule_id, "discount");
            }
        }
    }
}
