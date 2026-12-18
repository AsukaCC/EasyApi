use super::*;
use crate::auth::scoped::ScopedPermission::OpsRead;
use crate::settings::{cooldown::bad, ok};
use axum::extract::RawQuery;
use chrono::{DateTime, TimeDelta, Utc};

fn rates(current: i64, peak: i64, total: i64, seconds: i64) -> Value {
    let rate = |n: i64, secs: i64| (n as f64 / secs as f64 * 10.).round() / 10.;
    json!({"current":rate(current,60),"peak":rate(peak,60),"avg":rate(total,seconds)})
}

pub(super) async fn read(
    State(store): State<Store>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(resp) = authorize(&store, &credential, &mut tx, OpsRead, false).await? {
        return Ok(resp);
    }
    let params = form_urlencoded::parse(raw.as_deref().unwrap_or("").as_bytes());
    let get = |name| {
        params
            .clone()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.trim().to_owned())
            .unwrap_or_default()
    };
    let (window, minutes) = match get("window").to_ascii_lowercase().as_str() {
        "" | "1m" | "1min" => ("1min", 1),
        "5m" | "5min" => ("5min", 5),
        "30m" | "30min" => ("30min", 30),
        "1h" | "60m" | "60min" => ("1h", 60),
        _ => return Ok(bad("Invalid window")),
    };
    let platform = get("platform");
    let group = get("group_id");
    let group = if group.is_empty() {
        None
    } else {
        let Some(id) = parse_id(&group) else {
            return Ok(bad("Invalid group_id"));
        };
        Some(id)
    };
    let end = DateTime::<Utc>::from(std::time::SystemTime::now());
    let start = end - TimeDelta::minutes(minutes);
    let realtime = read_raw(&mut tx, panel::REALTIME).await?;
    let enabled = panel::enabled(realtime.as_deref().unwrap_or(""));
    let (requests, tokens, peak_req, peak_tok, cur_req, cur_tok) = if enabled {
        sqlx::query_as::<_, (i64, i64, i64, i64, i64, i64)>(concat!(
            include_str!("request_mode.sql"),
            include_str!("request_scope.sql"),
            include_str!("traffic.sql")
        ))
        .bind(start.timestamp_micros())
        .bind(end.timestamp_micros())
        .bind(platform.to_ascii_lowercase())
        .bind(&group)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::Unavailable)?
    } else {
        (0, 0, 0, 0, 0, 0)
    };
    tx.commit().await?;
    Ok(ok(json!({"enabled":enabled,"timestamp":end,"summary":{"window":window,"start_time":start,"end_time":end,
        "platform":platform,"group_id":group,"qps":rates(cur_req,peak_req,requests,minutes*60),
        "tps":rates(cur_tok,peak_tok,tokens,minutes*60)}})).into_response())
}
