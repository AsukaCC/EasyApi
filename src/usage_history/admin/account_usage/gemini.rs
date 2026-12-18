use super::{Result, Row, Store, source, today};
use crate::{
    accounts,
    groups::point_number,
    usage_history::{Error, charts::Total, midnight, repo::cost_e10},
};
use chrono::{DateTime, Duration, Timelike, Utc};
use chrono_tz::America::Los_Angeles;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

mod policy;

#[derive(sqlx::FromRow)]
struct Receipt {
    measured_us: i64,
    requested_model: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    cache_create: i64,
    cache_read: i64,
    actual_cost: String,
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    store: &Store,
    row: &Row,
    now: DateTime<Utc>,
) -> Result<Value> {
    let tier = accounts::gemini_quota_tier(store, &row.id, &row.kind, &row.envelope)
        .map_err(|_| Error::Storage)?;
    let mut limits = policy::Limits::for_tier(tier);
    limits.apply(tier, &store.8.tiers);
    limits.apply(tier, &store.8.policy);
    if let Some(raw) = sqlx::query_scalar::<_, String>(
        "SELECT value FROM gemini_quota_settings WHERE name='gemini_quota_policy'",
    )
    .fetch_optional(&mut *db)
    .await?
    {
        limits.apply(tier, &raw);
    }
    let day_start = midnight(now.with_timezone(&Los_Angeles).date_naive(), Los_Angeles);
    let minute = now
        .with_second(0)
        .and_then(|time| time.with_nanosecond(0))
        .ok_or(Error::Storage)?;
    // The Go service adds elapsed 24-hour intervals even on a DST transition.
    let mut day_reset =
        DateTime::from_timestamp_micros(day_start).ok_or(Error::Storage)? + Duration::days(1);
    if day_reset <= now {
        day_reset += Duration::days(1);
    }
    let archive = source(db).await?;
    let mut day: [Total; 3] = Default::default();
    let mut recent: [Total; 3] = Default::default();
    for archive in crate::usage_history::admin::repo::sources(archive) {
        let sql = format!(
            "SELECT m.measured_us,m.requested_model,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.actual_cost {} WHERE m.measured_us>=? AND m.measured_us<?",
            today::receipts_from(archive)
        );
        let mut receipts = sqlx::query_as::<_, Receipt>(&sql)
            .bind(json!([row.id]).to_string())
            .bind(day_start)
            .bind(now.timestamp_micros())
            .fetch(&mut *db);
        while let Some(r) = receipts.try_next().await? {
            let model = r
                .requested_model
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase();
            let pool = 1 + usize::from(model.contains("flash") || model.contains("lite"));
            let paid = cost_e10(&r.actual_cost, archive)?;
            let tokens = [
                r.input_tokens,
                r.output_tokens,
                r.cache_create,
                r.cache_read,
            ];
            day[if limits.daily[0] > 0 { 0 } else { pool }].add(tokens, 0, paid)?;
            if r.measured_us >= minute.timestamp_micros() {
                recent[if limits.minute[0] > 0 { 0 } else { pool }].add(tokens, 0, paid)?;
            }
        }
    }
    let mut info = json!({"updated_at":now,"five_hour":null});
    for (i, pool) in ["shared", "pro", "flash"].into_iter().enumerate() {
        for (label, caps, total, reset) in [
            ("daily", &limits.daily, &day[i], day_reset),
            (
                "minute",
                &limits.minute,
                &recent[i],
                minute + Duration::minutes(1),
            ),
        ] {
            let limit = caps[i];
            if limit <= 0 || (i != 0 && caps[0] > 0) {
                continue;
            }
            let mut window = json!({"utilization":(total.requests as f64 / limit as f64)*100.0,"resets_at":reset,
                "remaining_seconds":(reset-now).num_seconds(),"limit_requests":limit,"window_stats":{
                    "requests":total.requests,"tokens":total.tokens,"cost":point_number(total.paid,10),"standard_cost":0,"user_cost":0}});
            if total.requests != 0 {
                window["used_requests"] = total.requests.into();
            }
            info[format!("gemini_{pool}_{label}")] = window;
        }
    }
    Ok(info)
}
