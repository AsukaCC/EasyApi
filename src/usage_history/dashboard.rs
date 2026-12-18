use super::{
    INCOMPLETE, Result,
    charts::Total,
    filters::{Filters, Params, midnight},
    ok, repo,
};
use crate::{Store, groups::point_number};
use axum::{extract::State, http::HeaderMap, response::Response};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn write_totals(out: &mut Value, prefix: &str, total: &Total) {
    for (key, value) in total.row(true).as_object().expect("aggregate row").iter() {
        let suffix = if key == "total_tokens" { "tokens" } else { key };
        out[format!("{prefix}_{suffix}")] = value.clone();
    }
}

pub(super) async fn stats(
    State((store, zone)): State<(Store, Tz)>,
    h: HeaderMap,
) -> Result<Response> {
    let mut db = store.0.begin().await?;
    let owner = store.panel_owner_on(&mut db, &h).await?;
    let mut f = Filters::parse(&Params::parse(""), zone, false)?;
    f.archive = repo::check(&mut db, &owner, &f).await?;
    let concurrency: i64 = sqlx::query_scalar("SELECT concurrency FROM users WHERE id=?")
        .bind(&owner)
        .fetch_one(&mut *db)
        .await?;
    let (keys,active):(i64,i64)=sqlx::query_as("SELECT count(*),count(*) FILTER (WHERE status='active') FROM personal_keys WHERE user_id=? AND deleted_at IS NULL")
        .bind(&owner).fetch_one(&mut *db).await?;
    let now: DateTime<Utc> = std::time::SystemTime::now().into();
    let start = midnight(now.with_timezone(&zone).date_naive(), zone);
    let recent = now.timestamp_micros() - 300_000_000;
    let mut query = repo::scope(
        "SELECT m.measured_us,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,m.duration_ms,CASE WHEN g.platform='composite' THEN m.account_platform ELSE coalesce(nullif(g.platform,''),m.account_platform) END,m.archived",
        " LEFT JOIN groups g ON g.id=m.group_id",
        &owner,
        &f,
        false,
    );
    let mut rows = query
        .build_query_as::<(
            i64,
            i64,
            i64,
            i64,
            i64,
            String,
            String,
            Option<i64>,
            Option<String>,
            bool,
        )>()
        .fetch(&mut *db);
    let (mut all, mut today, mut last) = (Total::default(), Total::default(), Total::default());
    let (mut elapsed, mut timed) = (0_i128, 0_i64);
    let mut platforms = BTreeMap::<String, (Total, Total)>::new();
    while let Some((ts, i, o, c, r, b, p, d, platform, archive)) = rows.try_next().await? {
        let tokens = [i, o, c, r];
        let (base, paid) = (repo::cost_e10(&b, archive)?, repo::cost_e10(&p, archive)?);
        all.add(tokens, base, paid)?;
        if ts >= start {
            today.add(tokens, base, paid)?;
        }
        if ts >= recent {
            last.add([i, o, 0, 0], 0, 0)?;
        }
        if let Some(d) = d {
            elapsed += i128::from(d);
            timed += 1;
        }
        if paid > 0 {
            if archive && platform.is_none() {
                return Err(INCOMPLETE);
            }
            if let Some(name) = platform.filter(|p| !p.is_empty()) {
                let (a, t) = platforms.entry(name).or_default();
                a.add(tokens, base, paid)?;
                if ts >= start {
                    t.add(tokens, base, paid)?;
                }
            }
        }
    }
    drop(rows);
    let loads = store.2.user_occupancy(&mut db, Some(&owner), now).await?;
    let current = loads.get(&owner).map_or(0, |load| load.active);
    db.commit().await?;
    let mut data = json!({"total_api_keys":keys,"active_api_keys":active,"concurrency":concurrency,
        "current_concurrency":current,"average_duration_ms":if timed==0 {0.0} else {elapsed as f64/timed as f64},
        "rpm":last.requests/5,"tpm":last.tokens/5});
    write_totals(&mut data, "total", &all);
    write_totals(&mut data, "today", &today);
    if !platforms.is_empty() {
        let mut ordered: Vec<_> = platforms.into_iter().collect();
        ordered.sort_by_key(|(_, (a, _))| std::cmp::Reverse(a.paid));
        data["by_platform"]=Value::Array(ordered.into_iter().map(|(platform,(a,t))|json!({"platform":platform,"total_requests":a.requests,"total_tokens":a.tokens,"total_actual_cost":point_number(a.paid,10),"today_requests":t.requests,"today_tokens":t.tokens,"today_actual_cost":point_number(t.paid,10)})).collect());
    }
    Ok(ok(data))
}
