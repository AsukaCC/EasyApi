//! Homepage Top N: spending and user-trend rank by different token and tie-break rules.
use super::{
    Query,
    query_cache::{Key, QueryCache},
    repo,
};
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use crate::{
    Store,
    groups::point_number,
    usage_history::{
        Error, Result,
        filters::{Params, dashboard_dates, dashboard_range},
        ok,
        repo::cost_e10,
    },
};
use axum::{
    Router,
    body::{Body, Bytes},
    extract::{RawQuery, State},
    http::header,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Duration, NaiveDateTime, Timelike};
use chrono_tz::Tz;
use futures_util::{TryStreamExt, stream};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{QueryBuilder, SqliteConnection};
use std::{cmp::Reverse, collections::BTreeMap, convert::Infallible, sync::Arc, time::Instant};

pub(super) fn routes(cache: Arc<QueryCache>) -> Router<(Store, Tz)> {
    let trends = cache.clone();
    Router::new()
        .route(
            "/api/v1/admin/dashboard/users-trend",
            get(move |s, p, h| read(s, p, h, false, trends.clone())),
        )
        .route(
            "/api/v1/admin/dashboard/users-ranking",
            get(move |s, p, h| read(s, p, h, true, cache.clone())),
        )
}

fn positive(raw: &str) -> Option<usize> {
    raw.parse::<i64>()
        .ok()
        .filter(|n| *n > 0)
        .and_then(|n| usize::try_from(n).ok())
}
pub(super) fn snapshot_limit(p: &Params<'_>) -> usize {
    positive(p.raw("users_trend_limit").trim())
        .filter(|n| *n <= 50)
        .unwrap_or(12)
}

#[derive(Clone, Copy)]
pub(super) struct Range {
    start: i64,
    end: i64,
    zone: Tz,
    role: &'static str,
}
impl Range {
    pub(super) fn new(start: i64, end: i64, zone: Tz, role: &'static str) -> Self {
        Self {
            start,
            end,
            zone,
            role,
        }
    }
    fn bucket(self, us: i64, hourly: bool) -> Result<NaiveDateTime> {
        let wall = DateTime::from_timestamp_micros(us)
            .ok_or(Error::Storage)?
            .with_timezone(&self.zone)
            .naive_local();
        wall.date()
            .and_hms_opt(if hourly { wall.hour() } else { 0 }, 0, 0)
            .ok_or(Error::Storage)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Selection {
    range: Range,
    mode: Mode,
    limit: usize,
}

impl Selection {
    pub fn trend(range: Range, hourly: bool, paid: bool, limit: usize) -> Self {
        Self {
            range,
            mode: Mode::Trend { hourly, paid },
            limit,
        }
    }

    fn parse(p: &Params<'_>, site: Tz, ranking: bool) -> Result<Self> {
        let gran = p.get("granularity").unwrap_or("day");
        if !ranking && !matches!(gran, "day" | "hour") {
            return Err(Error::Http(400, "", "granularity must be day or hour"));
        }
        let role = Query::role(p, false)?;
        let zone = p.raw("timezone").parse().unwrap_or(site);
        let (start, end) = dashboard_range(p, zone);
        let range = Range::new(start, end, zone, role);
        if ranking {
            Ok(Self {
                range,
                mode: Mode::Spending,
                limit: positive(p.raw("limit").trim()).unwrap_or(12).min(50),
            })
        } else {
            Ok(Self::trend(
                range,
                gran == "hour",
                p.raw("metric").trim() == "actual_cost",
                positive(p.raw("limit")).unwrap_or(12),
            ))
        }
    }

    pub fn key(&self) -> Key {
        let r = &self.range;
        let mode = match self.mode {
            Mode::Trend { hourly, paid } => json!(["users-trend", hourly, paid]),
            Mode::Spending => json!("users-ranking"),
        };
        Sha256::digest(
            json!([mode, r.start, r.end, r.zone.name(), r.role, self.limit])
                .to_string()
                .as_bytes(),
        )
        .into()
    }

    pub async fn series(
        &self,
        db: &mut SqliteConnection,
        archive: bool,
        cache: &QueryCache,
    ) -> Result<(Series, bool)> {
        let key = self.key();
        if let Some(bytes) = cache.results.get(key, Instant::now()) {
            return Ok((
                serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?,
                true,
            ));
        }
        let Mode::Trend { hourly, .. } = self.mode else {
            return Err(Error::Storage);
        };
        let (users, _) = collect(db, self.range, self.mode, self.limit, archive).await?;
        let series = Series {
            users,
            bucket: self.range.bucket(self.range.start, hourly)?,
            last: self.range.bucket(self.range.end - 1, hourly)?,
            hourly,
            index: 0,
        };
        let bytes = Bytes::from(serde_json::to_vec(&series).map_err(|_| Error::Storage)?);
        cache.results.insert(key, bytes, Instant::now());
        Ok((series, false))
    }
}

async fn read(
    State((s, site)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    actor: AdminCredential,
    ranking: bool,
    cache: Arc<QueryCache>,
) -> Result<Response> {
    let p = Params::parse(raw.as_deref().unwrap_or(""));
    let parsed = Selection::parse(&p, site, ranking);
    let _guard = match &parsed {
        Ok(query) => Some(cache.load_lock(query.key()).lock_owned().await),
        Err(_) => None,
    };
    let mut tx = s.0.begin().await?;
    actor
        .actor_on(&mut tx, ScopedPermission::DashboardRead)
        .await?;
    let query = parsed?;
    let archive = repo::source(&mut tx).await?;
    let range = query.range;
    let mut data = dashboard_dates(range.start, range.end, range.zone)?;
    let (mut res, hit) = match query.mode {
        Mode::Spending => {
            let key = query.key();
            if let Some(bytes) = cache.results.get(key, Instant::now()) {
                tx.commit().await?;
                (
                    ok(serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?),
                    true,
                )
            } else {
                let (users, total) =
                    collect(&mut tx, range, query.mode, query.limit, archive).await?;
                tx.commit().await?;
                data["total_requests"] = json!(total.requests);
                data["total_tokens"] = json!(total.tokens);
                data["total_actual_cost"] = json!(point_number(total.paid, 10));
                data["ranking"] = Value::Array(users.iter().map(|u| u.row(&u.sum)).collect());
                let bytes = Bytes::from(serde_json::to_vec(&data).map_err(|_| Error::Storage)?);
                cache.results.insert_for(
                    key,
                    bytes,
                    Instant::now(),
                    std::time::Duration::from_secs(300),
                );
                (ok(data), false)
            }
        }
        Mode::Trend { hourly, paid } => {
            let (series, hit) = query.series(&mut tx, archive, &cache).await?;
            tx.commit().await?;
            data["metric"] = json!(if paid { "actual_cost" } else { "tokens" });
            data["granularity"] = json!(if hourly { "hour" } else { "day" });
            (series.response("trend", data), hit)
        }
    };
    res.headers_mut().insert(
        "x-snapshot-cache",
        axum::http::HeaderValue::from_static(if hit { "hit" } else { "miss" }),
    );
    Ok(res)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Sums {
    requests: i64,
    tokens: i64,
    base: i128,
    paid: i128,
}
impl Sums {
    fn add(&mut self, row: &Self) -> Result<()> {
        self.requests = self
            .requests
            .checked_add(row.requests)
            .ok_or(Error::Storage)?;
        self.tokens = self.tokens.checked_add(row.tokens).ok_or(Error::Storage)?;
        self.base = self.base.checked_add(row.base).ok_or(Error::Storage)?;
        self.paid = self.paid.checked_add(row.paid).ok_or(Error::Storage)?;
        Ok(())
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct User {
    id: String,
    email: String,
    username: String,
    sum: Sums,
    buckets: BTreeMap<NaiveDateTime, Sums>,
}
impl User {
    fn row(&self, b: &Sums) -> Value {
        json!({"user_id":self.id,"email":self.email,"username":self.username,"requests":b.requests,"tokens":b.tokens,"actual_cost":point_number(b.paid,10)})
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Spending,
    Trend { hourly: bool, paid: bool },
}
type Top = BTreeMap<(Reverse<i128>, Reverse<i64>, String), User>;
impl Mode {
    fn retain(self, top: &mut Top, u: User, limit: usize) {
        let (primary, tie) = match self {
            Self::Spending => (u.sum.paid, u.sum.tokens),
            Self::Trend { paid: true, .. } => (u.sum.paid, 0),
            Self::Trend { .. } => (u.sum.tokens.into(), 0),
        };
        top.insert((Reverse(primary), Reverse(tie), u.id.clone()), u);
        if top.len() > limit {
            top.pop_last();
        }
    }
}

#[derive(sqlx::FromRow)]
struct Entry {
    archived: bool,
    user_id: String,
    email: String,
    username: String,
    measured_us: i64,
    tokens: i64,
    base_cost: String,
    actual_cost: String,
}

async fn collect(
    db: &mut SqliteConnection,
    r: Range,
    mode: Mode,
    limit: usize,
    archive: bool,
) -> Result<(Vec<User>, Sums)> {
    let mut q = QueryBuilder::new(
        "SELECT m.archived,m.user_id,u.email,u.username,m.measured_us,m.base_cost,m.actual_cost,m.input_tokens+m.output_tokens+m.cache_create+m.cache_read",
    );
    if matches!(mode, Mode::Trend { .. }) {
        q.push("+m.image_tokens");
    }
    q.push(" AS tokens FROM usage_report_rows m JOIN users u ON u.id=m.user_id WHERE m.archived<=")
        .push_bind(archive)
        .push(" AND m.measured_us>=")
        .push_bind(r.start)
        .push(" AND m.measured_us<")
        .push_bind(r.end);
    match r.role {
        "regular" => q.push(" AND u.role<>'admin'"),
        "admin" => q.push(" AND u.role='admin'"),
        _ => &mut q,
    };
    q.push(" ORDER BY m.user_id");
    let mut rows = q.build_query_as::<Entry>().fetch(db);
    let mut top = Top::new();
    let mut current: Option<User> = None;
    let mut total = Sums::default();
    while let Some(row) = rows.try_next().await? {
        if current.as_ref().is_some_and(|u| u.id != row.user_id)
            && let Some(prev) = current.take()
        {
            mode.retain(&mut top, prev, limit);
        }
        let u = current.get_or_insert_with(|| User {
            id: row.user_id,
            email: row.email,
            username: row.username,
            sum: Sums::default(),
            buckets: BTreeMap::new(),
        });
        let delta = Sums {
            requests: 1,
            tokens: row.tokens,
            base: cost_e10(&row.base_cost, row.archived)?,
            paid: cost_e10(&row.actual_cost, row.archived)?,
        };
        u.sum.add(&delta)?;
        match mode {
            Mode::Spending => total.add(&delta)?,
            Mode::Trend { hourly, .. } => u
                .buckets
                .entry(r.bucket(row.measured_us, hourly)?)
                .or_default()
                .add(&delta)?,
        }
    }
    if let Some(last) = current {
        mode.retain(&mut top, last, limit);
    }
    Ok((top.into_values().collect(), total))
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Series {
    users: Vec<User>,
    bucket: NaiveDateTime,
    last: NaiveDateTime,
    hourly: bool,
    index: usize,
}
impl Series {
    pub(super) fn is_empty(&self) -> bool {
        self.users.is_empty() || self.bucket > self.last
    }
    pub(super) fn response(mut self, field: &'static str, metadata: Value) -> Response {
        // Match generate_series over *local* timestamps, including skipped DST hours. Only
        // observed buckets are stored. Emit zero-filled rows under HTTP backpressure after commit.
        let mut first = true;
        let mut prefix = Some(
            format!("{{\"code\":0,\"message\":\"success\",\"data\":{{\"{field}\":[").into_bytes(),
        );
        let mut metadata = Some(metadata);
        let parts = std::iter::from_fn(move || {
            metadata.as_ref()?;
            let mut bytes = prefix.take().unwrap_or_default();
            while bytes.len() < 16384 && !self.is_empty() {
                if !first {
                    bytes.push(b',');
                }
                first = false;
                let user = &self.users[self.index];
                let zero = Sums::default();
                let b = user.buckets.get(&self.bucket).unwrap_or(&zero);
                let mut row = user.row(b);
                row["cost"] = json!(point_number(b.base, 10));
                row["date"] = json!(
                    self.bucket
                        .format(if self.hourly {
                            "%Y-%m-%d %H:00"
                        } else {
                            "%Y-%m-%d"
                        })
                        .to_string()
                );
                serde_json::to_writer(&mut bytes, &row).expect("Value to Vec");
                self.index += 1;
                if self.index == self.users.len() {
                    self.index = 0;
                    self.bucket += if self.hourly {
                        Duration::hours(1)
                    } else {
                        Duration::days(1)
                    };
                }
            }
            if self.is_empty() {
                bytes.push(b']');
                for (k, v) in metadata
                    .take()
                    .expect("pending metadata")
                    .as_object()
                    .expect("dashboard metadata object")
                {
                    bytes.push(b',');
                    serde_json::to_writer(&mut bytes, k).expect("key to Vec");
                    bytes.push(b':');
                    serde_json::to_writer(&mut bytes, v).expect("Value to Vec");
                }
                bytes.extend_from_slice(b"}}");
            }
            Some(Ok::<_, Infallible>(bytes))
        });
        (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "private, no-store"),
            ],
            Body::from_stream(stream::iter(parts)),
        )
            .into_response()
    }
}
