use super::*;
use crate::groups::{point_number, point_units};
use axum::extract::Path;
use serde_json::Number;
use sqlx::{Row, sqlite::SqliteRow};

const DAY: i64 = 86_400_000_000;
const WINDOWS: [&str; 3] = ["daily", "weekly", "monthly"];

fn limit(group: &Value, key: &str) -> Result<i128> {
    match &group[format!("{key}_limit_usd")] {
        Value::Null => Ok(0),
        Value::Number(n) => point_units(n.as_str(), 8).map_err(|_| Error::Storage),
        _ => Err(Error::Storage),
    }
}

fn number(units: i128, scale: usize) -> Result<Number> {
    if units >= 0 {
        return Ok(point_number(units, scale));
    }
    let abs = units.checked_abs().ok_or(Error::Storage)?;
    format!("-{}", point_number(abs, scale))
        .parse()
        .map_err(|_| Error::Storage)
}

fn progress(
    r: &SqliteRow,
    name: &str,
    group: &Value,
    zone: Tz,
    now: DateTime<Utc>,
) -> Result<Value> {
    let expires: i64 = r.try_get("expires_at_us")?;
    let start: i64 = r.try_get("starts_at_us")?;
    let left = expires.saturating_sub(now.timestamp_micros()).max(0);
    let mut dto = json!({"id":r.try_get::<&str,_>("id")?,"group_name":name,"expires_at":stamp(expires)?,"expires_in_days":left / DAY+i64::from(left % DAY!=0)});
    for key in WINDOWS {
        let cap = limit(group, key)?;
        let Some(prev) = r.try_get::<Option<i64>, _>(format!("{key}_window_start_us").as_str())?
        else {
            continue;
        };
        if cap <= 0 {
            continue;
        }
        let used = point_units(r.try_get(format!("{key}_usage").as_str())?, 10)
            .map_err(|_| Error::Storage)?;
        let reset = match key {
            "daily" if repo::single_day(start, expires, zone)? => expires,
            "daily" => crate::usage_history::midnight(
                time(prev)?
                    .with_timezone(&zone)
                    .date_naive()
                    .succ_opt()
                    .ok_or(Error::Storage)?,
                zone,
            ),
            _ => prev
                .checked_add(if key == "weekly" { 7 * DAY } else { 30 * DAY })
                .ok_or(Error::Storage)?,
        };
        // Limits have 8 decimals, metered usage has 10. Only the display percentage is approximate.
        let remaining = number((cap * 100 - used).max(0), 10)?;
        let percentage = ((used as f64 / (cap * 100) as f64) * 100.).min(100.);
        let pct: Number = percentage.to_string().parse().map_err(|_| Error::Storage)?;
        let used = number(used, 10)?;
        let cap = point_number(cap, 8);
        dto[key] = json!({"limit_usd":cap,"limit_points":cap,"used_usd":used,"used_points":used,"remaining_usd":remaining,"remaining_points":remaining,"percentage":pct,"window_start":stamp(prev)?,"resets_at":stamp(reset)?,"resets_in_seconds":reset.saturating_sub(now.timestamp_micros()).max(0)/1_000_000});
    }
    Ok(dto)
}

fn member_progress(rows: Vec<repo::MemberRow>, zone: Tz, now: DateTime<Utc>) -> Result<Value> {
    let mut out = Vec::with_capacity(rows.len());
    for repo::MemberRow { raw, panel } in rows {
        if let Some(name) = raw.try_get::<Option<&str>, _>("group_name")? {
            let p = progress(&raw, name, &panel["group"], zone, now)?;
            out.push(json!({"subscription":panel,"progress":p}));
        }
    }
    Ok(Value::Array(out))
}

fn summary(rows: Vec<repo::MemberRow>, pending: Value) -> Result<Value> {
    let pending_count = pending.as_array().ok_or(Error::Storage)?.len();
    let mut total = 0_i128;
    let mut items = Vec::with_capacity(rows.len());
    for repo::MemberRow { panel, raw } in rows {
        let group = &panel["group"];
        let end = time(raw.try_get("expires_at_us")?)?.to_rfc3339_opts(SecondsFormat::Secs, true);
        let mut item = json!({"id":panel["id"],"group_id":panel["group_id"],"group_name":group["name"].as_str().unwrap_or_default(),"status":panel["status"],"reset_cards":panel["reset_cards"],"expires_at":end});
        for key in WINDOWS {
            let used = panel[format!("{key}_usage_usd")]
                .as_number()
                .ok_or(Error::Storage)?;
            let used = point_units(used.as_str(), 10).map_err(|_| Error::Storage)?;
            if key == "monthly" {
                total = total.checked_add(used).ok_or(Error::Storage)?;
            }
            for (field, units, scale) in [("used", used, 10), ("limit", limit(group, key)?, 8)] {
                if units != 0 {
                    let n = Value::Number(number(units, scale)?);
                    item[format!("{key}_{field}_usd")] = n.clone();
                    item[format!("{key}_{field}_points")] = n;
                }
            }
        }
        items.push(item);
    }
    let total = number(total, 10)?;
    Ok(
        json!({"active_count":items.len(),"total_used_usd":total,"total_used_points":total,"subscriptions":items,"pending_count":pending_count,"pending":pending}),
    )
}

pub(super) async fn member<const SUMMARY: bool>(
    State((store, zone)): State<(Store, Tz)>,
    h: HeaderMap,
) -> Result<Json<Value>> {
    let mut tx = store.0.begin().await?;
    let uid = owner(&store, &mut tx, &h, true).await?;
    let lang = h
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let now = DateTime::from(std::time::SystemTime::now());
    let rows = repo::rows(&mut tx, &uid, lang, true, zone, now, None).await?;
    let data = if SUMMARY {
        summary(
            rows,
            pending::list(&mut tx, Some(&uid), &Default::default()).await?,
        )?
    } else {
        member_progress(rows, zone, now)?
    };
    tx.commit().await?;
    Ok(ok(data))
}

async fn read_one(
    db: &mut SqliteConnection,
    id: &str,
    zone: Tz,
    now: DateTime<Utc>,
) -> Result<Value> {
    let r=sqlx::query("SELECT s.*,g.name AS group_name,g.config AS group_config FROM user_subscriptions s JOIN groups g ON g.id=s.group_id AND g.deleted_at IS NULL WHERE s.id=? AND s.deleted_at IS NULL").bind(id).fetch_optional(db).await?.ok_or(Error::ProgressNotFound)?;
    let group = serde_json::from_str(r.try_get("group_config")?).map_err(|_| Error::Storage)?;
    progress(&r, r.try_get("group_name")?, &group, zone, now)
}

pub(super) async fn one(
    State((store, zone)): State<(Store, Tz)>,
    credential: crate::auth::scoped::AdminCredential,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(
            &mut tx,
            crate::auth::scoped::ScopedPermission::SubscriptionRead,
        )
        .await?;
    repo::policy(&mut tx, true, false).await?;
    let data = read_one(
        &mut tx,
        &admin::canonical(&id).ok_or(Error::InvalidId)?,
        zone,
        DateTime::from(std::time::SystemTime::now()),
    )
    .await?;
    tx.commit().await?;
    Ok(ok(data))
}
