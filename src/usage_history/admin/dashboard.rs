//! The original admin dashboard applies the raw model selector only to the time series.
mod snapshot;
use super::{
    Query, overview,
    query_cache::{Key, QueryCache},
    repo,
    stats::{Bucket, Measures},
    users,
};
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use crate::{
    Store,
    usage_history::{
        Error, INCOMPLETE, Result,
        charts::Total,
        filters::{Params, dashboard_dates, dashboard_range},
        ok,
    },
};
use axum::{
    Router,
    extract::{RawQuery, State},
    http::HeaderMap,
    response::Response,
    routing::get,
};
use chrono::{DateTime, SecondsFormat, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, SqliteConnection};
use std::{
    cmp::Reverse,
    collections::BTreeMap,
    sync::Arc,
    time::{Instant, SystemTime},
};

#[derive(Clone, Copy, PartialEq)]
enum View {
    Trend,
    Models,
    Groups,
    Snapshot,
}
pub(super) fn routes() -> Router<(Store, Tz)> {
    let boot = Instant::now();
    let cache = Arc::new(QueryCache::default());
    let mut routes = Router::new().route(
        "/api/v1/admin/dashboard/stats",
        get(move |s, h| standalone_stats(s, h, boot)),
    );
    for (root, forced) in [
        ("/api/v1/admin/dashboard", false),
        ("/api/v1/admin/accounts/admin-usage", true),
    ] {
        for (path, view) in [
            ("trend", View::Trend),
            ("models", View::Models),
            ("groups", View::Groups),
            (
                if forced { "snapshot" } else { "snapshot-v2" },
                View::Snapshot,
            ),
        ] {
            let route = ChartRoute {
                view,
                forced,
                boot,
                cache: cache.clone(),
            };
            routes = routes.route(
                &format!("{root}/{path}"),
                get(move |s, p, h, headers| read(s, p, h, headers, route.clone())),
            );
        }
    }
    routes.merge(users::routes(cache))
}

#[derive(Clone, Copy)]
struct Options<'a> {
    view: View,
    stats: bool,
    trend: bool,
    models: bool,
    groups: bool,
    users_limit: Option<usize>,
    hourly: bool,
    source: &'a str,
    trend_model: Option<&'a str>,
}
impl<'a> Options<'a> {
    fn parse(p: &'a Params<'_>, view: View) -> Result<Self> {
        let snapshot = view == View::Snapshot;
        let gran = p.get("granularity").unwrap_or("day");
        if view == View::Trend && !matches!(gran, "day" | "hour") {
            return Err(Error::Http(400, "", "granularity must be day or hour"));
        }
        let source = if view == View::Models {
            match p.raw("model_source").trim() {
                "" | "requested" => "requested",
                v @ ("upstream" | "mapping") => v,
                _ => {
                    return Err(Error::Http(
                        400,
                        "",
                        "Invalid model_source, use requested/upstream/mapping",
                    ));
                }
            }
        } else {
            "requested"
        };
        let model = p.raw("model");
        Ok(Self {
            view,
            stats: snapshot && p.flag("include_stats", true),
            trend: view == View::Trend || (snapshot && p.flag("include_trend", true)),
            models: view == View::Models || (snapshot && p.flag("include_model_stats", true)),
            groups: view == View::Groups || (snapshot && p.flag("include_group_stats", false)),
            users_limit: (snapshot && p.flag("include_users_trend", false))
                .then(|| users::snapshot_limit(p)),
            hourly: gran.trim() == "hour",
            source,
            trend_model: (!model.trim().is_empty()).then_some(if snapshot {
                model.trim()
            } else {
                model
            }),
        })
    }
}

async fn standalone_stats(
    State((s, site)): State<(Store, Tz)>,
    actor: AdminCredential,
    boot: Instant,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    actor
        .actor_on(&mut tx, ScopedPermission::DashboardRead)
        .await?;
    let archive = repo::source(&mut tx).await?;
    let data = overview::read(
        &mut tx,
        site,
        "regular",
        archive,
        boot,
        false,
        s.8.dashboard_aggregation,
    )
    .await?;
    tx.commit().await?;
    Ok(ok(data))
}

#[derive(Clone)]
struct ChartRoute {
    view: View,
    forced: bool,
    boot: Instant,
    cache: Arc<QueryCache>,
}

struct ChartRequest<'a> {
    key: Key,
    query: Query,
    options: Options<'a>,
    range: (i64, i64),
    users: Option<users::Selection>,
}
impl<'a> ChartRequest<'a> {
    fn parse(p: &'a Params<'_>, site: Tz, view: View, forced: bool) -> Result<Self> {
        let mut q = Query::parse(
            &p.dashboard_filters(view == View::Snapshot),
            site,
            forced,
            false,
        )?;
        let mut opt = Options::parse(p, view)?;
        if q.role == "system" {
            // The test principal does not participate in user rankings or personal billing.
            opt.users_limit = None;
            opt.stats = false;
        }
        let (start, end) = dashboard_range(p, q.f.zone);
        q.f.start = Some(start);
        q.f.end = Some(end);
        let key = snapshot::key(&q, &opt, users::snapshot_limit(p));
        let user_query = opt.users_limit.map(|limit| {
            users::Selection::trend(
                users::Range::new(start, end, q.f.zone, q.role),
                opt.hourly,
                false,
                limit,
            )
        });
        Ok(Self {
            key,
            query: q,
            options: opt,
            range: (start, end),
            users: user_query,
        })
    }
}

async fn read(
    State((s, site)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    actor: AdminCredential,
    headers: HeaderMap,
    route: ChartRoute,
) -> Result<Response> {
    let ChartRoute {
        view,
        forced,
        boot,
        cache,
    } = route;
    let p = Params::parse(raw.as_deref().unwrap_or(""));
    let parsed = ChartRequest::parse(&p, site, view, forced);
    // Wait before taking a database connection; recheck authorization even on a cache hit.
    let mut guards = Vec::new();
    let mut components = Vec::new();
    let mut cached = None;
    if let Ok(request) = &parsed
        && request.query.role != "system"
    {
        cached = cache.results.get(request.key, Instant::now());
        if cached.is_none() {
            guards.push(cache.load_lock(request.key).lock_owned().await);
            cached = cache.results.get(request.key, Instant::now());
        }
        if cached.is_none() {
            components = snapshot::Component::for_snapshot(&request.query, &request.options);
            for part in &components {
                guards.push(cache.load_lock(part.key).lock_owned().await);
            }
            if let Some(query) = request.users {
                guards.push(cache.load_lock(query.key()).lock_owned().await);
            }
        }
    }
    let mut tx = s.0.begin().await?;
    let permission = if forced {
        ScopedPermission::FullAccess
    } else {
        ScopedPermission::DashboardRead
    };
    actor.actor_on(&mut tx, permission).await?;
    let ChartRequest {
        key,
        query: mut q,
        options: mut opt,
        range: (start, end),
        users: user_query,
    } = parsed?;
    repo::bind_source(&mut tx, &mut q).await?;
    let conditional = (view == View::Snapshot).then_some(&headers);
    if let Some(bytes) = cached {
        tx.commit().await?;
        return snapshot::response(&bytes, None, conditional);
    }
    for part in &mut components {
        part.reuse(&cache, &mut opt);
    }
    let users = if let Some(query) = user_query {
        Some(query.series(&mut tx, q.f.archive, &cache).await?.0)
    } else {
        None
    };
    let include_stats = opt.stats;
    let mut data = aggregate(&mut tx, &q, site, opt, start, end).await?;
    if include_stats {
        data["stats"] = overview::read(
            &mut tx,
            site,
            q.role,
            q.f.archive,
            boot,
            true,
            s.8.dashboard_aggregation,
        )
        .await?;
    }
    tx.commit().await?;
    for part in components {
        part.finish(&cache, &mut data)?;
    }
    let snapshot = snapshot::Payload {
        data,
        users: users.filter(|s| !s.is_empty()),
    };
    let bytes = snapshot.save((q.role != "system").then_some((cache.as_ref(), key)))?;
    snapshot::response(&bytes, Some(snapshot), conditional)
}

#[derive(sqlx::FromRow)]
struct Entry {
    archived: bool,
    #[sqlx(flatten)]
    amounts: Measures,
    measured_us: i64,
    requested_model: Option<String>,
    raw: String,
    upstream: String,
    group_id: String,
    group_name: String,
}

async fn aggregate(
    db: &mut SqliteConnection,
    q: &Query,
    site: Tz,
    o: Options<'_>,
    start: i64,
    end: i64,
) -> Result<Value> {
    let ts = |us| DateTime::from_timestamp_micros(us).ok_or(Error::Storage);
    let mut v = dashboard_dates(start, end, q.f.zone)?;
    let snap = o.view == View::Snapshot;
    if snap || o.trend {
        v["granularity"] = json!(if o.hourly { "hour" } else { "day" });
    }
    if snap {
        v["generated_at"] = json!(
            DateTime::<Utc>::from(SystemTime::now()).to_rfc3339_opts(SecondsFormat::Secs, true)
        );
    }
    if !(o.trend || o.models || o.groups) {
        return Ok(v);
    }
    let mut stmt = QueryBuilder::new(
        "SELECT m.archived,m.measured_us,m.requested_model,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,",
    );
    stmt.push(if o.groups || o.models {
        "m.account_base,m.rate"
    } else {
        "NULL AS account_base,'' AS rate"
    });
    stmt.push(",m.raw_model AS raw,m.upstream_model AS upstream");
    let join = if o.groups {
        stmt.push(",coalesce(m.group_id,'') AS group_id,coalesce(g.name,'') AS group_name");
        " LEFT JOIN groups g ON g.id=m.group_id"
    } else {
        stmt.push(",'' AS group_id,'' AS group_name");
        ""
    };
    let mut stmt = repo::scoped(stmt, join, q, false, true);
    if o.trend
        && !o.groups
        && !o.models
        && let Some(model) = o.trend_model
    {
        stmt.push(" AND m.raw_model=").push_bind(model);
    }
    let mut rows = stmt.build_query_as::<Entry>().fetch(db);
    let (mut trend, mut models, mut groups) = (
        BTreeMap::<String, Total>::new(),
        BTreeMap::<String, Bucket>::new(),
        BTreeMap::<(String, String), Bucket>::new(),
    );
    while let Some(e) = rows.try_next().await? {
        let (base, paid) = e.amounts.usage_costs(e.archived)?;
        if o.trend && o.trend_model.is_none_or(|m| m == e.raw) {
            let bucket = ts(e.measured_us)?
                .with_timezone(&site)
                .format(if o.hourly {
                    "%Y-%m-%d %H:00"
                } else {
                    "%Y-%m-%d"
                })
                .to_string();
            trend
                .entry(bucket)
                .or_default()
                .add(e.amounts.tokens(), base, paid)?;
        }
        if !o.models && !o.groups {
            continue;
        }
        let costs = (base, paid, e.amounts.account_cost(base, e.archived)?);
        if o.models {
            let label = match o.source {
                "upstream" => e.upstream,
                "mapping" => format!("{} -> {}", e.requested_model.ok_or(INCOMPLETE)?, e.upstream),
                _ => e.requested_model.ok_or(INCOMPLETE)?,
            };
            models.entry(label).or_default().add(&e.amounts, costs)?;
        }
        if o.groups {
            groups
                .entry((e.group_id, e.group_name))
                .or_default()
                .add(&e.amounts, costs)?;
        }
    }
    if o.trend && (!snap || !trend.is_empty()) {
        v["trend"] = Value::Array(
            trend
                .into_iter()
                .map(|(date, b)| {
                    let mut r = b.row(true);
                    r["date"] = json!(date);
                    r
                })
                .collect(),
        );
    }
    if o.models && (!snap || !models.is_empty()) {
        v["models"] = Value::Array(
            ranked(models)
                .into_iter()
                .map(|(m, b)| {
                    let mut r = b.row(true);
                    r["model"] = json!(m);
                    r
                })
                .collect(),
        );
    }
    if o.groups && (!snap || !groups.is_empty()) {
        v["groups"] = Value::Array(
            ranked(groups)
                .into_iter()
                .map(|((id, name), b)| {
                    let mut r = b.row(false);
                    r["group_id"] = json!(id);
                    r["group_name"] = json!(name);
                    r
                })
                .collect(),
        );
    }
    Ok(v)
}
fn ranked<K: Ord>(m: BTreeMap<K, Bucket>) -> Vec<(K, Bucket)> {
    let mut v: Vec<_> = m.into_iter().collect();
    v.sort_by_key(|(_, b)| Reverse(b.total.tokens));
    v
}
