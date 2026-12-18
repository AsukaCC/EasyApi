//! Minute-bucket admission rejections have their own history and health endpoint.
mod runtime;
use super::{Error, Store, authorize, parse_id};
use crate::auth::scoped::ScopedPermission::OpsRead;
use crate::{
    auth::scoped::AdminCredential,
    settings::{cooldown::bad, ok},
    usage_history::{ListParams, list_pagination},
};
use axum::{
    Router,
    extract::{RawQuery, State},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
pub(crate) use runtime::Runtime;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};
use std::net::{IpAddr, Ipv6Addr};

const NIL: &str = "00000000-0000-0000-0000-000000000000";
const REASONS: &[&str] = &[
    "query_api_key_deprecated",
    "api_key_required",
    "invalid_api_key",
    "invalid_auth_rate_limited",
    "api_key_auth_overloaded",
    "api_key_disabled",
    "ip_restricted",
    "user_inactive",
    "group_deleted",
    "group_disabled",
    "group_not_allowed",
    "group_unassigned",
    "other",
];
const ROUTES: &[&str] = &[
    "codex",
    "messages",
    "responses",
    "chat_completions",
    "images",
    "videos",
    "embeddings",
    "models",
    "other",
];
const PROTOCOLS: &[&str] = &["anthropic", "openai", "gateway", "other"];

pub(crate) fn normalize(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v) => Ipv6Addr::from(u128::from(v) & (u128::MAX << 64)).into(),
        v => v,
    }
}

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/v1/admin/ops/ingress-rejections", get(list))
        .route("/api/v1/admin/ops/ingress-rejections/health", get(health))
}
async fn health(
    State(store): State<Store>,
    credential: AdminCredential,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(response) = authorize(&store, &credential, &mut tx, OpsRead, false).await? {
        return Ok(response);
    }
    tx.commit().await?;
    Ok(ok(store.2.ingress.health()).into_response())
}

struct Filter {
    start: i64,
    end: i64,
    page: i64,
    size: i64,
    dimensions: Vec<(&'static str, String)>,
}
impl Filter {
    fn parse(raw: &str, now: DateTime<Utc>) -> Result<Self, &'static str> {
        let q = ListParams::parse(raw);
        let (start, end) = super::dashboard::time_range(&q, now)?;
        let (page, size) = list_pagination(&q, 1000);
        let size = size.min(200);
        let mut dimensions = Vec::new();
        for (param, column, allowed, error) in [
            ("reason", "reject_reason", REASONS, "Invalid reason"),
            (
                "route_family",
                "route_family",
                ROUTES,
                "Invalid route_family",
            ),
            ("protocol", "protocol", PROTOCOLS, "Invalid protocol"),
        ] {
            let v = q.raw(param).trim();
            if !v.is_empty() {
                if !allowed.contains(&v) {
                    return Err(error);
                }
                dimensions.push((column, v.to_owned()));
            }
        }
        let ip = q.raw("client_ip").trim();
        if !ip.is_empty() {
            dimensions.push((
                "client_ip",
                normalize(ip.parse().map_err(|_| "Invalid client_ip")?).to_string(),
            ));
        }
        for (name, error) in [
            ("user_id", "Invalid user_id"),
            ("api_key_id", "Invalid api_key_id"),
        ] {
            let v = q.raw(name).trim();
            if !v.is_empty() {
                let id = parse_id(v).ok_or(error)?;
                if id != NIL {
                    dimensions.push((name, id));
                }
            }
        }
        Ok(Self {
            start: start.timestamp_micros(),
            end: end.timestamp_micros(),
            page,
            size,
            dimensions,
        })
    }
    fn query(&self, select: &'static str) -> QueryBuilder<'_, Sqlite> {
        let mut q = QueryBuilder::new(select);
        q.push(" FROM ops_ingress_reject_aggregates WHERE bucket_us>=")
            .push_bind(self.start)
            .push(" AND bucket_us<")
            .push_bind(self.end);
        for (column, value) in &self.dimensions {
            q.push(" AND ").push(*column).push("=").push_bind(value);
        }
        q
    }
    async fn load(&self, db: &mut SqliteConnection) -> Result<Value, Error> {
        let ready:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1)
            OR EXISTS(SELECT 1 FROM ops_ingress_manifest JOIN legacy_usage_manifest USING(singleton,source_id))").fetch_one(&mut *db).await?;
        if !ready {
            return Err(Error::Unavailable);
        }
        let total: i64 = self
            .query("SELECT count(*)")
            .build_query_scalar()
            .fetch_one(&mut *db)
            .await?;
        let mut q=self.query("SELECT id,bucket_us,reject_reason,route_family,protocol,client_ip,user_id,api_key_id,request_count,first_us,last_us");
        q.push(" ORDER BY bucket_us DESC,id DESC LIMIT ")
            .push_bind(self.size)
            .push(" OFFSET ")
            .push_bind((self.page - 1) * self.size);
        let mut items = Vec::new();
        for row in q.build().fetch_all(db).await? {
            let time = |name| {
                DateTime::from_timestamp_micros(row.try_get(name)?).ok_or(Error::Unavailable)
            };
            let mut item = json!({"id":row.try_get::<String,_>("id")?,"bucket_start":time("bucket_us")?,"first_seen":time("first_us")?,
                "last_seen":time("last_us")?,"request_count":row.try_get::<i64,_>("request_count")?});
            for name in [
                "reject_reason",
                "route_family",
                "protocol",
                "client_ip",
                "user_id",
                "api_key_id",
            ] {
                let v: String = row.try_get(name)?;
                if !(matches!(name, "user_id" | "api_key_id") && v == NIL) {
                    item[name] = json!(v);
                }
            }
            items.push(item);
        }
        Ok(json!({"page":self.page,"page_size":self.size,"total":total,"items":items}))
    }
}
async fn list(
    State(store): State<Store>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(response) = authorize(&store, &credential, &mut tx, OpsRead, false).await? {
        return Ok(response);
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let f = match Filter::parse(raw.as_deref().unwrap_or(""), now) {
        Ok(f) => f,
        Err(msg) => return Ok(bad(msg)),
    };
    let data = f.load(&mut tx).await?;
    tx.commit().await?;
    Ok(ok(data).into_response())
}
