use super::{
    Error, Result, charts,
    filters::{Filters, Params, midnight, uuid},
    ok, repo,
};
use crate::{Store, groups::point_number};
use axum::{
    extract::{Path, RawQuery, State},
    http::HeaderMap,
    response::Response,
};
use chrono::{DateTime, Days, NaiveDate, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::SystemTime;

pub(super) async fn read(
    State((store, site)): State<(Store, Tz)>,
    Path(id): Path<String>,
    RawQuery(raw): RawQuery,
    headers: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let owner = store.panel_owner_on(&mut tx, &headers).await?;
    let key = uuid(&id, "Invalid API key ID")?;
    let params = Params::parse(raw.as_deref().unwrap_or(""));
    let days = parse_days(params.raw("days")).ok_or(Error::Http(
        400,
        "",
        "Invalid days, allowed range is 1-90",
    ))?;
    let zone = params.raw("timezone").parse().unwrap_or(site);
    let (first, today) = range(SystemTime::now().into(), zone, days);
    let mut filters = Filters::parse(&Params::parse(""), zone, false)?;
    filters.start = Some(midnight(first, zone));
    filters.end = Some(midnight(today + Days::new(1), zone));
    filters.key = Some(key);
    filters.archive = repo::check_with_denial(
        &mut tx,
        &owner,
        &filters,
        "Not authorized to access this API key's usage",
    )
    .await?;
    let daily = charts::daily_totals(&mut tx, &owner, &filters, site).await?;
    tx.commit().await?;
    Ok(ok(
        json!({"items":items(daily),"days":days,"start_date":first.to_string(),"end_date":today.to_string()}),
    ))
}

pub(crate) fn parse_days(raw: &str) -> Option<u64> {
    if raw.trim().is_empty() {
        return Some(30);
    }
    raw.parse::<u64>().ok().filter(|d| (1..=90).contains(d))
}
pub(super) fn range(now: DateTime<Utc>, zone: Tz, days: u64) -> (NaiveDate, NaiveDate) {
    let today = now.with_timezone(&zone).date_naive();
    (today - Days::new(days - 1), today)
}
pub(super) fn items(daily: BTreeMap<NaiveDate, charts::Total>) -> Vec<Value> {
    daily.into_iter().map(|(date, t)| json!({
        "date":date.to_string(),"requests":t.requests,"input_tokens":t.input,"output_tokens":t.output,
        "cache_read_tokens":t.read,"cache_write_tokens":t.create,"total_tokens":t.tokens,
        "cost":point_number(t.base,10),"actual_cost":point_number(t.paid,10)
    })).collect()
}
