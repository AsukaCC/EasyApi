use super::Filter;
use crate::auth::Error;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

pub(super) async fn require_source(db: &mut SqliteConnection, errors: bool) -> Result<(), Error> {
    let ready = sqlx::query_scalar::<_, bool>(concat!(
        include_str!("../request_mode.sql"),
        " SELECT errors_ready FROM mode"
    ))
    .fetch_optional(db)
    .await?;
    if ready.is_none_or(|complete| errors && !complete) {
        return Err(Error::Unavailable);
    }
    Ok(())
}

pub(super) async fn throughput(db: &mut SqliteConnection, filter: &Filter) -> Result<Value, Error> {
    let (seconds, label) = filter.bucket();
    let rows = filter
        .query::<(i64, i64, i64, Option<i64>, i64)>(scoped!("throughput.sql"))
        .bind(seconds * 1_000_000)
        .fetch_all(&mut *db)
        .await?;
    let mut buckets = BTreeMap::new();
    for (at, requests, tokens, switches, unknown) in rows {
        if unknown > 0 {
            return Err(Error::Unavailable);
        }
        buckets.insert(at, (requests, tokens, switches.unwrap_or_default()));
    }
    let rate = |n: i64| (n as f64 / seconds as f64 * 10.).round() / 10.;
    let points:Vec<_>=filter.timeline().map(|time|{
        let (requests,tokens,switches)=buckets.get(&time.timestamp_micros()).copied().unwrap_or_default();
        json!({"bucket_start":time,"request_count":requests,"token_consumed":tokens,"switch_count":switches,
            "qps":rate(requests),"tps":rate(tokens)})
    }).collect();
    let mut data = json!({"bucket":label,"points":points});
    if filter.group.is_some() {
        return Ok(data);
    }
    if filter.platform.is_empty() {
        let rows = filter
            .query::<(String, i64, i64)>(scoped!("platforms.sql"))
            .fetch_all(db)
            .await?;
        if !rows.is_empty() {
            data["by_platform"]=rows.into_iter().map(|(platform,requests,tokens)|
                json!({"platform":platform,"request_count":requests,"token_consumed":tokens})).collect();
        }
    } else {
        let rows = filter
            .query::<(String, String, i64, i64)>(scoped!("groups.sql"))
            .fetch_all(db)
            .await?;
        if !rows.is_empty() {
            data["top_groups"]=rows.into_iter().map(|(id,name,requests,tokens)|
                json!({"group_id":id,"group_name":name,"request_count":requests,"token_consumed":tokens})).collect();
        }
    }
    Ok(data)
}

pub(super) async fn errors(db: &mut SqliteConnection, filter: &Filter) -> Result<Value, Error> {
    let (seconds, label) = filter.bucket();
    let rows = filter
        .query::<(i64, i64, i64, i64, i64, i64, i64, i64)>(scoped!("errors.sql"))
        .bind(seconds * 1_000_000)
        .fetch_all(db)
        .await?;
    let mut buckets = BTreeMap::new();
    for (at, total, limited, sla, provider, limited_429, overload, unknown) in rows {
        if unknown > 0 {
            return Err(Error::Unavailable);
        }
        buckets.insert(at, (total, limited, sla, provider, limited_429, overload));
    }
    let points:Vec<_>=filter.timeline().map(|time|{
        let (total,limited,sla,provider,limited_429,overload)=buckets.get(&time.timestamp_micros()).copied().unwrap_or_default();
        json!({"bucket_start":time,"error_count_total":total,"business_limited_count":limited,"error_count_sla":sla,
        "upstream_error_count_excl_429_529":provider,"upstream_429_count":limited_429,"upstream_529_count":overload})
    }).collect();
    Ok(json!({"bucket":label,"points":points}))
}

pub(super) async fn distribution(
    db: &mut SqliteConnection,
    filter: &Filter,
) -> Result<Value, Error> {
    let rows = filter
        .query::<(i64, i64, i64, i64, i64)>(scoped!("distribution.sql"))
        .fetch_all(db)
        .await?;
    let mut total = 0;
    let mut items = Vec::with_capacity(rows.len());
    for (status, n, sla, limited, unknown) in rows {
        if unknown > 0 {
            return Err(Error::Unavailable);
        }
        total += n;
        items.push(json!({"status_code":status,"total":n,"sla":sla,"business_limited":limited}));
    }
    Ok(json!({"items":items,"total":total}))
}

pub(super) async fn latency(db: &mut SqliteConnection, filter: &Filter) -> Result<Value, Error> {
    let rows = filter
        .query::<(String, i64)>(scoped!("latency.sql"))
        .fetch_all(db)
        .await?;
    let total: i64 = rows.iter().map(|(_, n)| n).sum();
    let buckets: Vec<_> = rows
        .into_iter()
        .map(|(label, n)| json!({"range":label,"count":n}))
        .collect();
    Ok(
        json!({"start_time":filter.start,"end_time":filter.end,"platform":filter.platform,"group_id":filter.group,
        "total_requests":total,"buckets":buckets}),
    )
}
