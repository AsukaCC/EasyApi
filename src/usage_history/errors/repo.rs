use super::{Error, Query, Result};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

#[derive(sqlx::FromRow)]
pub(super) struct Event {
    pub id: String,
    pub created_us: i64,
    pub model: String,
    pub endpoint: String,
    pub phase: String,
    pub kind: String,
    pub status_code: i64,
    pub upstream_status_code: Option<i64>,
    pub platform: String,
    pub message: String,
    pub key_name: String,
    pub key_deleted: bool,
    pub group_name: Option<String>,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
    pub stream: bool,
    pub request_type: Option<i64>,
    pub error_body: Option<String>,
}
const COLUMNS: &str = "SELECT e.id,e.created_us,e.model,e.endpoint,e.phase,e.kind,e.status_code,e.upstream_status_code,e.platform,e.message,coalesce(k.name,'') key_name,k.deleted_at IS NOT NULL key_deleted,g.name group_name,e.client_ip,e.user_agent,e.stream,e.request_type,";
const TABLE: &str = " FROM user_error_events e";
const JOINS: &str = " LEFT JOIN personal_keys k ON k.id=e.key_id AND k.user_id=e.user_id LEFT JOIN groups g ON g.id=e.group_id";
pub(super) async fn check(db: &mut SqliteConnection) -> Result<()> {
    let allow: bool = sqlx::query_scalar(
        "SELECT allow_user_view_error_requests FROM panel_settings WHERE singleton=1",
    )
    .fetch_one(&mut *db)
    .await
    .unwrap_or(false);
    if !allow {
        return Err(Error::Http(403, "", "Error requests view is disabled"));
    }
    let verified: Option<bool> =
        sqlx::query_scalar("SELECT native_dispatch OR EXISTS(SELECT 1 FROM legacy_error_manifest e JOIN legacy_usage_manifest u USING(source_id) WHERE e.singleton=1 AND u.singleton=1) FROM installation WHERE singleton=1")
            .fetch_optional(db)
            .await?;
    if verified != Some(true) {
        return Err(Error::Http(
            503,
            "ERROR_HISTORY_INCOMPLETE",
            "Historical error requests have not been verified",
        ));
    }
    Ok(())
}
fn scope<'a>(rows: bool, owner: &'a str, f: &'a Query) -> QueryBuilder<'a, Sqlite> {
    let mut q = QueryBuilder::new(if rows { COLUMNS } else { "SELECT count(*)" });
    if rows {
        q.push("NULL error_body");
    }
    q.push(TABLE);
    if rows {
        q.push(JOINS);
    }
    q.push(" WHERE e.user_id=")
        .push_bind(owner)
        .push(" AND e.is_count_tokens=0 AND (e.status_code>=400 OR e.kind='cyber_policy')");
    if let Some(n) = f.start {
        q.push(" AND e.created_us>=").push_bind(n);
    }
    if let Some(n) = f.end {
        q.push(" AND e.created_us<").push_bind(n);
    }
    if let Some(id) = &f.key {
        q.push(" AND e.key_id=").push_bind(id);
    }
    if let Some(status) = f.status {
        q.push(" AND coalesce(e.upstream_status_code,e.status_code)=")
            .push_bind(status);
    }
    if !f.model.is_empty() {
        q.push(" AND e.model LIKE ")
            .push_bind(format!(
                "%{}%",
                f.model
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            ))
            .push(" ESCAPE '\\'");
    }
    q.push(match f.category.as_str() {
        "auth" => " AND e.phase='auth'",
        "service_unavailable" => " AND e.phase='routing'",
        "upstream" => " AND e.phase IN ('upstream','network','account_auth')",
        "internal" => " AND e.phase='internal'",
        "quota" => " AND e.kind IN ('billing_error','subscription_error')",
        "rate_limit" => " AND e.kind='rate_limit_error'",
        "invalid_request" => " AND e.kind='invalid_request_error'",
        "cyber" => " AND e.phase='request' AND e.kind='cyber_policy'",
        _ => "",
    });
    q
}
pub(super) async fn list(
    db: &mut SqliteConnection,
    owner: &str,
    f: &Query,
) -> Result<(i64, Vec<Event>)> {
    let count = scope(false, owner, f)
        .build_query_scalar()
        .fetch_one(&mut *db)
        .await?;
    let dir = if f.asc { " ASC" } else { " DESC" };
    let rows = scope(true, owner, f)
        .push(" ORDER BY ")
        .push(f.order)
        .push(dir)
        .push(",e.id")
        .push(dir)
        .push(" LIMIT ")
        .push_bind(f.size)
        .push(" OFFSET ")
        .push_bind((f.page - 1) * f.size)
        .build_query_as()
        .fetch_all(db)
        .await?;
    Ok((count, rows))
}
pub(super) async fn detail(
    db: &mut SqliteConnection,
    owner: &str,
    id: &str,
) -> Result<Option<Event>> {
    Ok(QueryBuilder::<Sqlite>::new(COLUMNS)
        .push("e.error_body")
        .push(TABLE)
        .push(JOINS)
        .push(" WHERE e.user_id=")
        .push_bind(owner)
        .push(" AND e.id=")
        .push_bind(id)
        .build_query_as()
        .fetch_optional(db)
        .await?)
}
