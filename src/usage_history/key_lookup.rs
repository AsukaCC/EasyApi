//! Chart data for the public Key lookup, scoped by the authenticated credential.
use super::{
    Error, Result,
    charts::{self, Total},
    daily,
    filters::{Filters, Params, midnight, wall},
    measures::{Bucket, Measures},
    repo,
};
use chrono::{DateTime, Days, Duration, NaiveDate, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::{cmp::Reverse, collections::BTreeMap};

pub(crate) async fn attach_key_charts(
    db: &mut SqliteConnection,
    (owner, key): (&str, &str),
    params: &Params<'_>,
    days: u64,
    now: DateTime<Utc>,
    site: Tz,
    body: &mut Value,
) {
    let Ok(archive) = repo::archived(db).await else {
        return;
    };
    // Only the dates and timezone come from the caller.
    let Ok(mut filters) = Filters::parse(&Params::parse(""), site, false) else {
        return;
    };
    filters.key = Some(key.to_owned());
    filters.archive = archive;
    if let Ok(usage) = summary(db, owner, &filters, now, site).await {
        body["usage"] = usage;
    }
    let zone = params.raw("timezone").parse().unwrap_or(site);
    let (first, last) = daily::range(now, zone, days);
    filters.start = Some(midnight(first, zone));
    filters.end = Some(midnight(last + Days::new(1), zone));
    if let Ok(rows) = charts::daily_totals(db, owner, &filters, site).await {
        body["daily_usage"] = Value::Array(daily::items(rows));
    }
    let (start, end) = model_range(params, now, site);
    if let Ok(rows) = models(db, owner, key, archive, start, end).await
        && !rows.is_empty()
    {
        body["model_stats"] = Value::Array(rows);
    }
}

async fn summary(
    db: &mut SqliteConnection,
    owner: &str,
    filters: &Filters,
    now: DateTime<Utc>,
    site: Tz,
) -> Result<Value> {
    let today_start = midnight(now.with_timezone(&site).date_naive(), site);
    let recent_start = (now - Duration::minutes(5)).timestamp_micros();
    let mut query = repo::scope(
        "SELECT m.measured_us,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,
        m.base_cost,m.actual_cost,m.archived,m.duration_ms",
        "",
        owner,
        filters,
        false,
    );
    let mut rows = query
        .build_query_as::<(i64, i64, i64, i64, i64, String, String, bool, Option<i64>)>()
        .fetch(db);
    let (mut total, mut today) = (Total::default(), Total::default());
    let (mut recent_requests, mut recent_tokens) = (0_i64, 0_i64);
    let (mut duration, mut timed) = (0_i128, 0_i64);
    while let Some((us, i, o, c, r, base, paid, archived, ms)) = rows.try_next().await? {
        let base = repo::cost_e10(&base, archived)?;
        let paid = repo::cost_e10(&paid, archived)?;
        let prior_tokens = total.tokens;
        total.add([i, o, c, r], base, paid)?;
        if us >= today_start {
            today.add([i, o, c, r], base, paid)?;
        }
        if us >= recent_start {
            recent_requests += 1;
            recent_tokens += total.tokens - prior_tokens;
        }
        if let Some(ms) = ms {
            duration += i128::from(ms);
            timed += 1;
        }
    }
    let average = if timed == 0 {
        0.0
    } else {
        duration as f64 / timed as f64
    };
    Ok(
        json!({"total":total.row(true),"today":today.row(true),"average_duration_ms":average,
        "rpm":recent_requests/5,"tpm":recent_tokens/5}),
    )
}

fn model_range(params: &Params<'_>, now: DateTime<Utc>, site: Tz) -> (i64, i64) {
    let date = |name| {
        let raw = params.raw(name);
        NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .ok()
            .filter(|d| raw.len() == 10 && d.format("%Y-%m-%d").to_string() == raw)
    };
    let start = date("start_date")
        .map(|d| midnight(d, site))
        .unwrap_or_else(|| {
            wall(
                now.with_timezone(&site).naive_local() - Duration::days(30),
                site,
            )
        });
    let end = date("end_date")
        .map(|d| midnight(d + Days::new(1), site))
        .unwrap_or(now.timestamp_micros());
    (start, end)
}

#[derive(sqlx::FromRow)]
struct ModelEntry {
    requested_model: Option<String>,
    archived: bool,
    has_admin_fields: bool,
    archived_account_points: Option<String>,
    #[sqlx(flatten)]
    amounts: Measures,
}

async fn models(
    db: &mut SqliteConnection,
    owner: &str,
    key: &str,
    archive: bool,
    start: i64,
    end: i64,
) -> Result<Vec<Value>> {
    let mut rows = sqlx::query_as::<_,ModelEntry>("SELECT m.requested_model,m.archived,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,
        m.base_cost,m.actual_cost,m.account_base,m.rate,
        h.admin_doc IS NOT NULL AS has_admin_fields, nullif(h.doc->'account_billed_points','null') AS archived_account_points
        FROM usage_report_rows m LEFT JOIN legacy_usage_history h ON m.archived=1 AND h.id=m.id WHERE m.user_id=? AND m.key_id=? AND m.archived<=?
        AND m.measured_us>=? AND m.measured_us<?")
        .bind(owner).bind(key).bind(archive).bind(start).bind(end).fetch(db);
    let mut models = BTreeMap::<String, Bucket>::new();
    while let Some(row) = rows.try_next().await? {
        let model = row.requested_model.ok_or(Error::Storage)?;
        let (base, paid) = row.amounts.usage_costs(row.archived)?;
        let account = if row.archived && !row.has_admin_fields {
            let points = row
                .archived_account_points
                .as_deref()
                .ok_or(super::INCOMPLETE)?;
            crate::groups::wide_units(points, 14)
                .ok()
                .filter(|n| *n >= 0)
                .ok_or(Error::Storage)?
        } else {
            row.amounts.account_cost(base, row.archived)?
        };
        models
            .entry(model)
            .or_default()
            .add(&row.amounts, (base, paid, account))?;
    }
    let mut models: Vec<_> = models.into_iter().collect();
    models.sort_by_key(|(_, b)| Reverse(b.total.tokens));
    Ok(models
        .into_iter()
        .map(|(model, b)| {
            let mut row = b.row(true);
            row["model"] = json!(model);
            row
        })
        .collect())
}
