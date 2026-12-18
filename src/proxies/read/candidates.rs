use crate::proxies::{Error, Result, success};
use axum::{http::StatusCode, response::Response};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};

const COLUMNS: &str = "p.id,p.name,p.protocol,p.host,p.port,p.status,strftime('%Y-%m-%dT%H:%M:%SZ',p.expires_at,'unixepoch') expires_at";
const UNAVAILABLE: Error =
    Error::ProxyFailure(StatusCode::SERVICE_UNAVAILABLE, "", "代理查询暂不可用");

fn candidate(row: &SqliteRow) -> Result<Value> {
    Ok(json!({
        "id":row.try_get::<String,_>("id")?, "name":row.try_get::<String,_>("name")?,
        "protocol":row.try_get::<String,_>("protocol")?, "host":row.try_get::<String,_>("host")?,
        "port":row.try_get::<i64,_>("port")?, "status":row.try_get::<String,_>("status")?,
        "expires_at":row.try_get::<Option<String>,_>("expires_at")?
    }))
}

fn valid_id(raw: &str) -> Result<&str> {
    let id = raw.trim();
    uuid::Uuid::parse_str(id).map_err(|_| Error::Bad("代理 ID 无效"))?;
    Ok(id)
}

pub(super) async fn detail(db: &mut SqliteConnection, raw: &str) -> Result<Value> {
    let id = valid_id(raw)?;
    let missing = Error::ProxyFailure(StatusCode::NOT_FOUND, "", "代理不存在");
    let row = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM current_upstream_proxies p WHERE p.id=?"
    ))
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(|_| missing.clone())?
    .ok_or(missing)?;
    candidate(&row)
}

pub(super) async fn list(
    db: &mut SqliteConnection,
    pairs: &[(String, String)],
    all: bool,
) -> Result<Response> {
    let first = |key: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };
    let number = |key: &str, default: i64| -> Result<i64> {
        match first(key) {
            Some(s) if !s.is_empty() => s
                .parse::<i64>()
                .ok()
                .filter(|n| (1..=1_000_000).contains(n))
                .ok_or(Error::Bad("分页参数必须为正整数且不超过 1000000")),
            _ => Ok(default),
        }
    };
    let page = number("page", 1)?;
    let size = number("page_size", 50)?.min(100);
    let offset = (page - 1) * size;
    let (total, rows) = if first("ids").is_some() {
        let mut ids = Vec::new();
        for raw in pairs
            .iter()
            .filter(|(k, _)| k == "ids")
            .flat_map(|(_, s)| s.split(','))
            .filter(|s| !s.trim().is_empty())
        {
            let id = valid_id(raw)?;
            if !ids.contains(&id) {
                ids.push(id);
            }
            if ids.len() > 100 {
                return Err(Error::Bad("一次最多读取 100 个已选代理"));
            }
        }
        let sql = format!(
            "SELECT {COLUMNS} FROM json_each(?) i JOIN current_upstream_proxies p ON p.id=i.value ORDER BY i.key"
        );
        let selected = sqlx::query(&sql)
            .bind(json!(ids).to_string())
            .fetch_all(&mut *db)
            .await
            .map_err(|_| UNAVAILABLE)?;
        (
            selected.len() as i64,
            selected
                .into_iter()
                .skip(offset as usize)
                .take(size as usize)
                .collect(),
        )
    } else {
        let search = first("search").unwrap_or_default().trim();
        if search.len() > 100 {
            return Err(Error::Bad("搜索关键词不能超过 100 字节"));
        }
        let pattern = format!("(?i){}", regex::escape(search));
        let port = search
            .parse::<i64>()
            .ok()
            .filter(|n| (1..=65535).contains(n));
        let sample = all && first("page").is_none() && first("page_size").is_none();
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
        let filter = "FROM current_upstream_proxies p WHERE status='active' AND (?1=0 OR expires_at IS NULL OR expires_at>?2) AND (?3='' OR id=?3 OR name REGEXP ?4 OR host REGEXP ?4 OR port=?5)";
        let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) {filter}"))
            .bind(sample)
            .bind(now)
            .bind(search)
            .bind(&pattern)
            .bind(port)
            .fetch_one(&mut *db)
            .await
            .map_err(|_| UNAVAILABLE)?;
        let order = if sample { "random()" } else { "p.id DESC" };
        let sql = format!("SELECT {COLUMNS} {filter} ORDER BY {order} LIMIT ?6 OFFSET ?7");
        let rows = sqlx::query(&sql)
            .bind(sample)
            .bind(now)
            .bind(search)
            .bind(&pattern)
            .bind(port)
            .bind(size)
            .bind(offset)
            .fetch_all(db)
            .await
            .map_err(|_| UNAVAILABLE)?;
        (total, rows)
    };
    let items = rows.iter().map(candidate).collect::<Result<Vec<_>>>()?;
    let pages = (total + size - 1) / size;
    if all {
        let mut reply = success(json!(items));
        for (name, value) in [
            ("x-total-count", total),
            ("x-page", page),
            ("x-page-size", size),
            ("x-total-pages", pages),
        ] {
            reply.headers_mut().insert(name, value.into());
        }
        Ok(reply)
    } else {
        Ok(success(
            json!({"items":items,"total":total,"page":page,"page_size":size,"pages":pages.max(1)}),
        ))
    }
}
