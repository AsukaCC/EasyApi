use super::super::{panel, read_raw};
use super::{Error, Filter, Store};
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
mod health;
mod segments;

pub(super) fn requested_mode(raw: &str) -> Option<&'static str> {
    form_urlencoded::parse(raw.as_bytes())
        .find(|(k, _)| k == "mode")
        .and_then(|(_, v)| (!v.trim().is_empty()).then(|| panel::query_mode(&v)))
}

fn rate(current: i64, peak: i64, total: i64, seconds: f64, degraded: bool) -> Value {
    let rounded = |v: f64| (v * 10.).round() / 10.;
    let avg = rounded(total as f64 / seconds);
    let mut current = rounded(current as f64 / 60.);
    let mut peak = rounded(peak as f64 / 60.);
    if degraded {
        if current <= 0. {
            current = avg;
        }
        if peak <= 0. {
            peak = current.max(avg);
        }
    }
    json!({"current":current,"peak":peak,"avg":avg})
}
async fn output(db: &mut SqliteConnection, f: &Filter) -> Result<Value, Error> {
    let Some(rows) = segments::bounded(
        db,
        f.query::<(i64, f64, f64, i64)>(scoped!("overview/output.sql")),
        2000,
    )
    .await?
    else {
        return Ok(Value::Null);
    };
    let mut value = json!({"p5":null,"p10":null,"p50":null,"avg":null,"sample_count":0});
    for (p, v, avg, count) in rows {
        value[format!("p{p}")] = json!(v);
        value["avg"] = json!(avg);
        value["sample_count"] = json!(count);
    }
    Ok(value)
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    store: &Store,
    f: &Filter,
    requested: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Option<Value>, Error> {
    let mut mode = match requested {
        Some(mode) => mode,
        None => panel::query_mode(
            read_raw(db, panel::QUERY_MODE)
                .await?
                .as_deref()
                .unwrap_or(""),
        ),
    };
    if mode == "auto" && store.8.ops.use_preaggregated_tables == Some(false) {
        mode = "raw";
    }
    let Some(segment) = segments::read(db, f, now, mode).await? else {
        return Ok(None);
    };
    let totals = segment.totals;
    let count = totals
        .success
        .checked_add(totals.error_total)
        .ok_or(Error::Unavailable)?;
    let sla_count = totals
        .success
        .checked_add(totals.error_sla)
        .ok_or(Error::Unavailable)?;
    let ratio = |n: i64| {
        if sla_count == 0 {
            0.
        } else {
            (10000. * (n as f64 / sla_count as f64)).round() / 10000.
        }
    };
    let error_rate = ratio(totals.error_sla);
    let upstream_rate = ratio(totals.provider);
    let current = f.range(f.end - TimeDelta::minutes(1), f.end);
    let (requests, tokens) = current
        .query::<(i64, i64)>(scoped!("overview/current.sql"))
        .fetch_one(&mut *db)
        .await?;
    let peaks = segments::bounded(
        db,
        f.query::<(i64, i64)>(scoped!("overview/peak.sql")),
        1500,
    )
    .await?;
    let degraded = segment.degraded || peaks.is_none();
    let (peak_req, peak_tok) = peaks
        .and_then(|rows| rows.into_iter().next())
        .unwrap_or_default();
    let seconds = (f.end - f.start).as_seconds_f64();
    let seconds = if seconds <= 0. { 1. } else { seconds };
    let output = output(db, f).await?;
    let (system, jobs, score) = health::read(
        db,
        store.0.options().get_max_connections(),
        now,
        count <= 0 && sla_count <= 0 && totals.error_total <= 0,
        error_rate.max(upstream_rate),
        segment.ttft.p99_ms,
    )
    .await;
    Ok(Some(json!({
        "start_time":f.start,"end_time":f.end,"platform":f.platform,"group_id":f.group,
        "health_score":score,"system_metrics":system,"job_heartbeats":jobs,"success_count":totals.success,
        "error_count_total":totals.error_total,"business_limited_count":totals.limited,"error_count_sla":totals.error_sla,
        "request_count_total":count,"request_count_sla":sla_count,"token_consumed":totals.tokens,
        "sla":ratio(totals.success),"error_rate":error_rate,"upstream_error_rate":upstream_rate,
        "upstream_error_count_excl_429_529":totals.provider,"upstream_429_count":totals.provider_429,
        "upstream_529_count":totals.provider_529,"qps":rate(requests,peak_req,count,seconds,degraded),
        "tps":rate(tokens,peak_tok,totals.tokens,seconds,degraded),"output_tps":output,
        "duration":segment.duration,"ttft":segment.ttft
    })))
}
