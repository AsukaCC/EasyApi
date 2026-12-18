use super::{
    AdminCredential, Error, Filter, RawQuery, Response, State, Store, authorize, bad, charts, ok,
};
use crate::auth::scoped::ScopedPermission::OpsRead;
use axum::response::IntoResponse;
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::json;
use sqlx::Row;

struct Params {
    range: String,
    filter: Filter,
    page: Option<i64>,
    limit: i64,
}
impl Params {
    fn parse(raw: &str, now: DateTime<Utc>) -> Result<Self, &'static str> {
        let fields = form_urlencoded::parse(raw.as_bytes());
        let get = |name| {
            fields
                .clone()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let range = get("time_range").unwrap_or_else(|| "30d".into());
        let duration = match range.as_str() {
            "30m" => TimeDelta::minutes(30),
            "1h" => TimeDelta::hours(1),
            "1d" => TimeDelta::days(1),
            "15d" => TimeDelta::days(15),
            "30d" => TimeDelta::days(30),
            _ => return Err("invalid time_range"),
        };
        let filter = Filter {
            start: now - duration,
            end: now,
            platform: get("platform").unwrap_or_default().to_ascii_lowercase(),
            group: get("group_id")
                .map(|id| super::super::parse_id(&id).ok_or("invalid group_id"))
                .transpose()?,
        };
        let page = get("page");
        let size = get("page_size");
        let parse = |s: &str, max: i64, err| {
            s.parse::<i64>()
                .ok()
                .filter(|n| (1..=max).contains(n))
                .ok_or(err)
        };
        let (page, limit) = if let Some(top) = get("top_n") {
            if page.is_some() || size.is_some() {
                return Err("invalid query: top_n cannot be used with page/page_size");
            }
            (None, parse(&top, 100, "invalid top_n")?)
        } else {
            let page = parse(page.as_deref().unwrap_or("1"), i64::MAX, "invalid page")?;
            let limit = parse(size.as_deref().unwrap_or("20"), 100, "invalid page_size")?;
            page.checked_mul(limit).ok_or("invalid page")?;
            (Some(page), limit)
        };
        Ok(Self {
            range,
            filter,
            page,
            limit,
        })
    }
}

pub(super) async fn read(
    State(store): State<Store>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut db = store.0.begin().await?;
    if let Err(response) = authorize(&store, &credential, &mut db, OpsRead, false).await? {
        return Ok(response);
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let params = match Params::parse(raw.as_deref().unwrap_or(""), now) {
        Ok(params) => params,
        Err(message) => return Ok(bad(message)),
    };
    charts::require_source(&mut db, false).await?;
    let f = params.filter;
    let rows = sqlx::query(scoped!("token_stats.sql"))
        .bind(f.start.timestamp_micros())
        .bind(f.end.timestamp_micros())
        .bind(&f.platform)
        .bind(&f.group)
        .bind(params.limit)
        .bind((params.page.unwrap_or(1) - 1) * params.limit)
        .fetch_all(&mut *db)
        .await?;
    db.commit().await?;
    let mut items = Vec::with_capacity(rows.len());
    let mut total = 0;
    for row in rows {
        total = row.try_get::<i64, _>("total")?;
        let Some(model) = row.try_get::<Option<String>, _>("model")? else {
            continue;
        };
        items.push(
            json!({"model":model,"request_count":row.try_get::<i64,_>("request_count")?,
            "avg_tokens_per_sec":row.try_get::<Option<f64>,_>("avg_tokens_per_sec")?,
            "avg_first_token_ms":row.try_get::<Option<f64>,_>("avg_first_token_ms")?,
            "total_output_tokens":row.try_get::<i64,_>("total_output_tokens")?,
            "avg_duration_ms":row.try_get::<i64,_>("avg_duration_ms")?,
            "requests_with_first_token":row.try_get::<i64,_>("requests_with_first_token")?}),
        );
    }
    let mut result = json!({"time_range":params.range,"start_time":f.start,"end_time":f.end,"total":total,"items":items});
    if !f.platform.is_empty() {
        result["platform"] = json!(f.platform);
    }
    if let Some(id) = f.group {
        result["group_id"] = json!(id);
    }
    if let Some(page) = params.page {
        result["page"] = json!(page);
        result["page_size"] = json!(params.limit);
    } else {
        result["top_n"] = json!(params.limit);
    }
    Ok(ok(result).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn top_n_and_paging_preserve_exclusive_metadata_and_reject_overflow() {
        let now = DateTime::<Utc>::UNIX_EPOCH;
        let top = Params::parse("top_n=5&platform=OpenAI", now).unwrap();
        assert_eq!(
            (
                top.page,
                top.limit,
                top.range.as_str(),
                top.filter.platform.as_str()
            ),
            (None, 5, "30d", "openai")
        );
        assert_eq!(
            Params::parse("page=2&time_range=15d", now).unwrap().page,
            Some(2)
        );
        for raw in [
            "top_n=0",
            "top_n=101",
            "top_n=10&page=1",
            "page_size=101",
            "page=9223372036854775807",
            "time_range=7d",
        ] {
            assert!(Params::parse(raw, now).is_err(), "{raw}");
        }
    }
}
