//! Read and maintain panel redemption records with the same validation and timing as the original API.
use super::{AdminCredential, Error, Result, ScopedPermission, Store, success};
use crate::{
    usage_history::{ListParams, list_pagination},
    wallet::Amount,
};
use axum::{
    Router,
    extract::{Path, RawQuery, State},
    response::Response,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
mod batch;
mod consume;
mod generate;
mod panel;
mod response;
mod rights;
mod target;

pub(super) fn router(timezone: chrono_tz::Tz) -> Router<Store> {
    let locks = consume::Locks::default();
    Router::new()
        .route(
            "/api/v1/admin/redeem-codes/batch-update",
            post(batch::update),
        )
        .route(
            "/api/v1/admin/redeem-codes/generate",
            post(generate::handler),
        )
        .route(
            "/api/v1/redeem",
            post(move |s, h, l, b| consume::member(s, h, l, b, timezone))
                .layer(axum::Extension(locks.clone())),
        )
        .route(
            "/api/v1/admin/redeem-codes/create-and-redeem",
            post(move |s, c, h, l, b| target::handler(s, c, h, l, b, timezone))
                .layer(axum::Extension(locks)),
        )
        .route("/api/v1/redeem/history", get(response::history))
        .route("/api/v1/admin/redeem-codes", get(list))
        .route("/api/v1/admin/redeem-codes/stats", get(stats))
        .route(
            "/api/v1/admin/redeem-codes/export",
            get(move |s, a, q| panel::export(s, a, q, timezone)),
        )
        .route(
            "/api/v1/admin/redeem-codes/{id}",
            get(detail).delete(panel::delete),
        )
        .route(
            "/api/v1/admin/redeem-codes/{id}/expire",
            post(panel::expire),
        )
        .route(
            "/api/v1/admin/redeem-codes/batch-delete",
            post(panel::batch_delete),
        )
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    code: String,
    #[sqlx(rename = "type")]
    kind: String,
    value: String,
    status: String,
    used_by: Option<String>,
    used_us: Option<i64>,
    notes: Option<String>,
    created_us: i64,
    expires_us: Option<i64>,
    group_id: Option<String>,
    validity_days: i64,
    bonus_validity_days: i64,
    #[sqlx(default)]
    email: Option<String>,
}

fn now() -> i64 {
    DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}

fn id(raw: &str) -> Result<String> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|id| id.to_string())
        .map_err(|_| Error::Protected("", "Invalid redeem code ID"))
}

async fn read(
    store: &Store,
    credential: &AdminCredential,
) -> Result<sqlx::Transaction<'static, Sqlite>> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    Ok(tx)
}

fn amount(raw: &str) -> Result<Amount> {
    Amount::from_decimal_text(raw).ok_or(Error::Data)
}

struct Filter<'a> {
    kind: &'a str,
    status: &'a str,
    search: &'a str,
    sort: &'static str,
    ascending: bool,
    at: i64,
}
impl<'a> Filter<'a> {
    fn new(p: &'a ListParams<'_>) -> Self {
        let search = p.raw("search").trim();
        let cut = search.floor_char_boundary(search.len().min(100));
        Self {
            kind: p.raw("type"),
            status: p.raw("status"),
            search: &search[..cut],
            sort: match p.raw("sort_by").trim().to_ascii_lowercase().as_str() {
                "type" => "r.type",
                "code" => "r.code",
                "status" => "r.status",
                "value" => "r.value COLLATE promo_amount",
                "used_at" => "r.used_us",
                "created_at" => "r.created_us",
                "expires_at" => "r.expires_us",
                _ => "r.id",
            },
            ascending: p.raw("sort_order").trim().eq_ignore_ascii_case("asc"),
            at: now(),
        }
    }
    fn query(&self, prefix: &'static str) -> QueryBuilder<'_, Sqlite> {
        let mut q = QueryBuilder::new(prefix);
        q.push(" FROM redeem_codes r LEFT JOIN users u ON u.id=r.used_by AND u.deleted_at IS NULL WHERE 1=1");
        if !self.kind.is_empty() {
            q.push(" AND r.type=").push_bind(self.kind);
        }
        match self.status {
            "" => (),
            "expired" => {
                q.push(" AND (r.status='expired' OR (r.status='unused' AND r.expires_us<=")
                    .push_bind(self.at)
                    .push("))");
            }
            "unused" => {
                q.push(" AND r.status='unused' AND (r.expires_us IS NULL OR r.expires_us>")
                    .push_bind(self.at)
                    .push(")");
            }
            value => {
                q.push(" AND r.status=").push_bind(value);
            }
        }
        if !self.search.is_empty() {
            q.push(" AND (");
            for (i, name) in ["r.code", "u.email"].iter().enumerate() {
                if i != 0 {
                    q.push(" OR ");
                }
                q.push("instr(lower(").push(*name).push("),lower(").push_bind(self.search).push("))>0 OR (length(").push(*name)
                    .push(")<>length(CAST(").push(*name).push(" AS BLOB)) AND EXISTS (WITH RECURSIVE pos(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM pos WHERE i<length(")
                    .push(*name).push(")) SELECT 1 FROM pos WHERE substr(").push(*name).push(",i,length(").push_bind(self.search).push("))=")
                    .push_bind(self.search).push(" COLLATE promo_fold))");
            }
            q.push(")");
        }
        q
    }
    fn records(&self) -> QueryBuilder<'_, Sqlite> {
        let mut query = self.query("SELECT r.*,u.email");
        let direction = if self.ascending {
            " ASC NULLS LAST"
        } else {
            " DESC NULLS FIRST"
        };
        query.push(" ORDER BY ").push(self.sort).push(direction);
        if self.sort != "r.id" {
            query.push(",r.id").push(direction);
        }
        query
    }
}
async fn list(
    State(store): State<Store>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response> {
    let mut tx = read(&store, &credential).await?;
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let filter = Filter::new(&p);
    let (page, size) = list_pagination(&p, 1000);
    let total: i64 = filter
        .query("SELECT count(*)")
        .build_query_scalar()
        .fetch_one(&mut *tx)
        .await?;
    let rows = filter
        .records()
        .push(" LIMIT ")
        .push_bind(size)
        .push(" OFFSET ")
        .push_bind((page - 1) * size)
        .build_query_as::<Row>()
        .fetch_all(&mut *tx)
        .await?;
    let items = response::items(&mut tx, rows, filter.at).await?;
    tx.commit().await?;
    Ok(success(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":1+(total-1).max(0)/size}),
    ))
}

struct History {
    rows: Vec<Row>,
    page: i64,
    size: i64,
    total: Option<i64>,
}

async fn history_rows(
    db: &mut SqliteConnection,
    owner: &str,
    pagination: Option<(i64, i64)>,
) -> Result<History> {
    // The original array also includes admin adjustments. For the personal table,
    // apply its type filter before counting or slicing so pages cannot have gaps.
    let query = |select: &'static str| {
        let mut q = QueryBuilder::<Sqlite>::new(select);
        q.push(" FROM redeem_codes WHERE used_by=").push_bind(owner);
        if pagination.is_some() {
            q.push(" AND type IN ('balance','concurrency','subscription')");
        }
        q
    };
    let (page, size, total) = if let Some((requested, size)) = pagination {
        let total: i64 = query("SELECT count(*)")
            .build_query_scalar()
            .fetch_one(&mut *db)
            .await?;
        let last = 1 + (total - 1).max(0) / size;
        (requested.min(last), size, Some(total))
    } else {
        (1, 25, None)
    };
    let rows = query("SELECT *")
        .push(if pagination.is_some() {
            " ORDER BY used_us DESC, id DESC LIMIT "
        } else {
            " ORDER BY used_us DESC NULLS FIRST, id DESC LIMIT "
        })
        .push_bind(size)
        .push(" OFFSET ")
        .push_bind((page - 1) * size)
        .build_query_as::<Row>()
        .fetch_all(&mut *db)
        .await?;
    Ok(History {
        rows,
        page,
        size,
        total,
    })
}

async fn find(db: &mut SqliteConnection, id: &str) -> Result<Row> {
    sqlx::query_as("SELECT * FROM redeem_codes WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Error::RedeemMissing)
}
async fn detail(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(key): Path<String>,
) -> Result<Response> {
    let mut tx = read(&store, &credential).await?;
    let item = find(&mut tx, &id(&key)?).await?.admin_value(now())?;
    tx.commit().await?;
    Ok(success(item))
}

async fn stats(State(store): State<Store>, credential: AdminCredential) -> Result<Response> {
    let mut tx = read(&store, &credential).await?;
    let counts:Vec<(String,String,i64)>=sqlx::query_as(
        "SELECT type,CASE WHEN status='unused' AND expires_us<=? THEN 'expired' ELSE status END AS effective,count(*)
         FROM redeem_codes GROUP BY type,effective").bind(now()).fetch_all(&mut *tx).await?;
    let mut by_type = std::collections::BTreeMap::from(
        [
            "balance",
            "concurrency",
            "subscription",
            "invitation",
            "trial",
        ]
        .map(|t| (t.to_owned(), 0_i64)),
    );
    let (mut total, mut active, mut used, mut expired) = (0, 0, 0, 0);
    for (kind, status, count) in counts {
        total += count;
        *by_type.entry(kind).or_default() += count;
        match status.as_str() {
            "unused" => active += count,
            "used" => used += count,
            "expired" => expired += count,
            _ => (),
        }
    }
    let mut value = Amount::default();
    let mut rows = sqlx::query_scalar::<_, String>(
        "SELECT value FROM redeem_codes WHERE type='balance' AND status='used'",
    )
    .fetch(&mut *tx);
    while let Some(raw) = rows.try_next().await? {
        let n = amount(&raw)?;
        if n > Amount::default() {
            value.add(n).ok_or(Error::Data)?;
        }
    }
    drop(rows);
    tx.commit().await?;
    Ok(success(
        json!({"total_codes":total,"active_codes":active,"used_codes":used,"expired_codes":expired,"total_value_distributed":crate::groups::point_number(value.units(),8),"by_type":by_type}),
    ))
}
