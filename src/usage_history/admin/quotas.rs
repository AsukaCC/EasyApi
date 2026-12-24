//! Read a consistent local snapshot. Group platform and provider platform are deliberately distinct.
mod points;
use super::{Error, Params, Result, Store, Tz, ok, repo::source, stats::Measures};
use crate::accounts::weekly::{Projection, Sample};
use axum::{
    Router,
    extract::{RawQuery, State},
    http::HeaderMap,
    response::Response,
    routing::get,
};
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use points::{Amounts, Summary};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) fn routes() -> Router<(Store, Tz)> {
    Router::new()
        .route(
            "/api/v1/admin/dashboard/account-quotas",
            get(|s, q, h| handle(s, q, h, false)),
        )
        .route(
            "/api/v1/admin/dashboard/account-quotas/accounts",
            get(|s, q, h| handle(s, q, h, true)),
        )
}
async fn handle(
    State((s, _)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    h: HeaderMap,
    detail: bool,
) -> Result<Response> {
    let claims = s.admin_claims(&h)?;
    let mut tx = s.0.begin().await?;
    Store::admin_on(&mut tx, &claims).await?;
    let p = Params::parse(raw.as_deref().unwrap_or(""));
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let data = read(&mut tx, &p, detail, now).await?;
    tx.commit().await?;
    Ok(ok(data))
}

#[derive(sqlx::FromRow)]
struct Account {
    id: String,
    name: String,
    platform: String,
    quota_projection: Option<String>,
    rate_limit_reset_at: Option<i64>,
    unavailable: bool,
    fable_limit_until: Option<i64>,
    used_percent: Option<f64>,
    observed_us: Option<i64>,
    reset_us: Option<i64>,
}
struct Row {
    id: String,
    name: String,
    platform: String,
    sample: Option<Sample>,
    rate_limit_reset_at: Option<i64>,
    limited: bool,
    models: usize,
    unavailable: bool,
    amounts: Amounts,
}
impl Account {
    fn project(self, now: i64) -> Result<Row> {
        let p: Projection =
            serde_json::from_str(self.quota_projection.as_deref().ok_or(Error::Storage)?)
                .map_err(|_| Error::Storage)?;
        let sample = self
            .used_percent
            .map(|pct| Sample {
                pct,
                observed: self.observed_us,
                reset: self.reset_us,
                source: "anthropic_passive".into(),
            })
            .into_iter()
            .chain(p.samples)
            .find(|s| s.fresh(now));
        let models = p.model_resets.into_iter().filter(|&ts| ts > now).count()
            + usize::from(
                p.fable.is_some_and(|t| t > now)
                    || self.fable_limit_until.is_some_and(|t| t > now / 1_000_000),
            );
        Ok(Row {
            id: self.id,
            name: self.name,
            platform: self.platform,
            limited: self
                .rate_limit_reset_at
                .is_some_and(|t| t > now / 1_000_000),
            rate_limit_reset_at: self.rate_limit_reset_at,
            unavailable: self.unavailable,
            sample,
            models,
            amounts: Amounts::default(),
        })
    }
}
fn instant(t: i64) -> String {
    DateTime::from_timestamp_micros(t)
        .expect("i64 micros")
        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
}
impl Row {
    fn dto(&self) -> Value {
        let known = self.amounts.known();
        let pct = self.sample.as_ref().map_or(0., |s| s.pct);
        let mut w = json!({"known":known,"used_percent":pct,"remaining_percent":self.sample.as_ref().map_or(0.,|_|100.-pct),"used_points":self.amounts.used(),"estimated_total_points":self.amounts.total(),"estimated_remaining_points":self.amounts.remaining()});
        if let Some(s) = &self.sample {
            w["source"] = json!(s.source);
            if let Some(t) = s.reset {
                w["reset_at"] = json!(instant(t));
            }
            if let Some(t) = s.observed {
                w["observed_at"] = json!(instant(t));
            }
            if let Some((l, r)) = s.window() {
                w["window_start"] = json!(instant(l));
                w["window_end"] = json!(instant(r));
            }
        }
        let mut out = json!({"id":self.id,"name":self.name,"platform":self.platform,"status":"active","schedulable":true,"weekly":w,"rate_limited":self.limited,"state":if !known{"unknown"}else if self.limited{"rate_limited"}else if self.unavailable{"temporarily_unavailable"}else{"available"}});
        if self.models > 0 {
            out["model_rate_limit_count"] = json!(self.models);
        }
        if let Some(t) = self
            .rate_limit_reset_at
            .and_then(|t| DateTime::from_timestamp(t, 0))
        {
            out["rate_limit_reset_at"] =
                json!(t.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true));
        }
        out
    }
}
async fn read(db: &mut SqliteConnection, p: &Params<'_>, detail: bool, now: i64) -> Result<Value> {
    let gid = detail.then(|| p.raw("group_id"));
    let platform = p.raw("platform");
    let accounts=sqlx::query_as::<_,Account>(
        "SELECT a.id,a.name,a.platform,d.quota_projection,d.rate_limit_reset_at,d.fable_limit_until,
                coalesce(d.overload_until>?1 OR d.temp_unschedulable_until>?1 OR (d.auto_pause AND d.expires_at<=?1),0) AS unavailable,
                o.used_percent,o.observed_us,o.reset_us
         FROM upstream_accounts a LEFT JOIN upstream_account_data d ON d.account_id=a.id
         LEFT JOIN account_weekly_observation o ON o.account_id=a.id
         WHERE a.deleted_at IS NULL AND (d.account_id IS NULL OR (d.status='active' AND d.schedulable AND d.fingerprint_cooldown_until_us IS NULL))
           AND EXISTS(SELECT 1 FROM upstream_account_groups b JOIN groups g ON b.group_id=g.id
                      WHERE b.account_id=a.id AND g.status='active' AND g.deleted_at IS NULL
                        AND (?2 IS NULL OR (g.id=?2 AND (?3='' OR g.platform=?3))))"
    ).bind(now/1_000_000).bind(gid).bind(platform).fetch_all(&mut *db).await?;
    let mut rows = HashMap::new();
    let mut windows = Vec::new();
    let mut latest = None;
    for a in accounts {
        let r = a.project(now)?;
        if let Some(s) = &r.sample {
            latest = latest.max(s.observed);
            if let Some((l, h)) = s.window() {
                windows.push(json!([r.id, l, h]));
            }
        }
        rows.insert(r.id.clone(), r);
    }
    if !windows.is_empty() {
        let costs = costs(db, &windows).await?;
        for (id, cost) in costs {
            let r = rows.get_mut(&id).ok_or(Error::Storage)?;
            if let Some(s) = &r.sample {
                r.amounts = Amounts::estimate(cost, s.pct);
            }
        }
    }
    if detail {
        let offset = p.raw("offset").parse::<i64>().unwrap_or(0).max(0) as usize;
        let limit = p
            .raw("limit")
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=200).contains(n))
            .unwrap_or(50);
        let mut rows: Vec<_> = rows.into_values().collect();
        rows.sort_by_cached_key(|r| (r.name.to_lowercase(), r.id.clone()));
        let total = rows.len();
        return Ok(
            json!({"accounts":rows.iter().skip(offset).take(limit).map(Row::dto).collect::<Vec<_>>(),"total":total,"limit":limit,"offset":offset}),
        );
    }
    let groups:Vec<(String,String,String)>=sqlx::query_as("SELECT id,name,platform FROM groups WHERE deleted_at IS NULL AND status='active' ORDER BY sort_order,id").fetch_all(&mut *db).await?;
    let links:Vec<(String,String)>=sqlx::query_as("SELECT b.account_id,b.group_id FROM upstream_account_groups b JOIN groups g ON g.id=b.group_id WHERE g.status='active' AND g.deleted_at IS NULL").fetch_all(&mut *db).await?;
    let mut members: HashMap<_, Vec<_>> = HashMap::new();
    for (id, gid) in &links {
        if rows.contains_key(id) {
            members.entry(gid.as_str()).or_default().push(id.as_str());
        }
    }
    let mut platforms: BTreeMap<String, (Vec<Value>, HashSet<&str>)> = BTreeMap::new();
    for (id, name, platform) in groups {
        let (list, union) = platforms.entry(platform).or_default();
        let mut s = Summary::default();
        for &key in members.get(id.as_str()).into_iter().flatten() {
            let r = &rows[key];
            s.add(&r.amounts, r.limited);
            union.insert(key);
        }
        list.push(json!({"id":id,"name":name,"summary":s.dto()}));
    }
    let cards = platforms
        .into_iter()
        .map(|(platform, (groups, ids))| {
            let mut s = Summary::default();
            for id in ids {
                let r = &rows[id];
                s.add(&r.amounts, r.limited);
            }
            json!({"platform":platform,"groups":groups,"summary":s.dto()})
        })
        .collect::<Vec<_>>();
    let mut out = json!({"generated_at":instant(now),"platforms":cards});
    if let Some(t) = latest {
        out["latest_observed_at"] = json!(instant(t));
    }
    Ok(out)
}
#[derive(sqlx::FromRow)]
struct Cost {
    archived: bool,
    id: String,
    #[sqlx(flatten)]
    m: Measures,
}
async fn costs(db: &mut SqliteConnection, windows: &[Value]) -> Result<HashMap<String, i128>> {
    let archive = source(db).await?;
    let sql = "WITH windows AS (SELECT value->>0 AS local_id, value->>1 AS start_us,value->>2 AS end_us FROM json_each(?1))
        SELECT w.local_id AS id,m.archived,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,m.account_base,m.rate
        FROM windows w LEFT JOIN account_import_origins o ON o.account_id=w.local_id
            AND o.source_id=(SELECT source_id FROM legacy_usage_manifest WHERE singleton=1)
        JOIN usage_report_rows m ON ((m.archived=0 AND m.account_id=w.local_id)
            OR (?2 AND m.archived=1 AND m.account_id=o.source_account_id))
        WHERE m.measured_us BETWEEN w.start_us AND w.end_us";
    let mut sums = HashMap::new();
    let mut cursor = sqlx::query_as::<_, Cost>(sql)
        .bind(serde_json::to_string(windows).map_err(|_| Error::Storage)?)
        .bind(archive)
        .fetch(db);
    while let Some(c) = cursor.try_next().await? {
        let (base, _) = c.m.usage_costs(c.archived)?;
        let amt = c.m.account_cost(base, c.archived)?;
        let sum = sums.entry(c.id).or_insert(0i128);
        *sum = sum.checked_add(amt).ok_or(Error::Storage)?;
    }
    Ok(sums)
}
