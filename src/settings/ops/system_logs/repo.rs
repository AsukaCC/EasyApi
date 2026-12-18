use super::{Error, FIELDS, Filter, Value, json};
use chrono::DateTime;
use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};

pub(super) async fn ready(db: &mut SqliteConnection) -> Result<(), Error> {
    let ready:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1)
        OR EXISTS(SELECT 1 FROM ops_system_log_manifest JOIN legacy_usage_manifest USING(singleton,source_id))").fetch_one(db).await?;
    if ready {
        Ok(())
    } else {
        Err(Error::Unavailable)
    }
}

// PostgreSQL ILIKE uses Unicode case folding and treats % and _ as wildcards.
fn pattern(raw: &str) -> String {
    let mut out = String::from("(?is)^");
    let wrapped = format!("%{raw}%");
    let mut chars = wrapped.chars();
    while let Some(c) = chars.next() {
        match c {
            '%' => out.push_str(".*"),
            '_' => out.push('.'),
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push_str(&regex::escape(&next.to_string()))
                }
            }
            _ => out.push_str(&regex::escape(&c.to_string())),
        }
    }
    out.push('$');
    out
}

impl Filter {
    fn query(&self, statement: &'static str) -> QueryBuilder<'_, Sqlite> {
        let mut q = QueryBuilder::new(statement);
        q.push(" FROM ops_system_logs WHERE 1=1");
        if let Some(start) = self.start {
            q.push(" AND created_us>=")
                .push_bind(start.timestamp_micros());
        }
        if let Some(end) = self.end {
            q.push(" AND created_us<").push_bind(end.timestamp_micros());
        }
        for (&column, value) in &self.values {
            if column == "q" {
                let re = pattern(value);
                q.push(" AND (");
                let mut terms = q.separated(" OR ");
                for col in [
                    "message",
                    "coalesce(request_id,'')",
                    "coalesce(client_request_id,'')",
                    "extra",
                ] {
                    terms
                        .push(col)
                        .push_unseparated(" REGEXP ")
                        .push_bind_unseparated(re.clone());
                }
                q.push(")");
            } else {
                q.push(" AND ").push(column).push("=").push_bind(value);
            }
        }
        q
    }
    fn conditions(&self) -> Value {
        let mut audit = json!({});
        for name in FIELDS {
            let field = if name == "q" { "query" } else { name };
            if let Some(value) = self.values.get(name) {
                audit[field] = json!(crate::ops_log_redact::field(field, value));
            } else if super::id_error(name).is_none() {
                audit[field] = json!("");
            }
        }
        if let Some(start) = self.start {
            audit["start_time"] = json!(start);
        }
        if let Some(end) = self.end {
            audit["end_time"] = json!(end);
        }
        audit
    }
}

pub(super) async fn list(
    db: &mut SqliteConnection,
    filter: &Filter,
    page: i64,
    size: i64,
) -> Result<Value, Error> {
    let total: i64 = filter
        .query("SELECT count(*)")
        .build_query_scalar()
        .fetch_one(&mut *db)
        .await?;
    let mut q=filter.query("SELECT id,created_us,host,level,component,message,request_id,client_request_id,user_id,api_key_id,account_id,platform,model,extra");
    q.push(" ORDER BY created_us DESC,id DESC LIMIT ")
        .push_bind(size)
        .push(" OFFSET ")
        .push_bind((page - 1) * size);
    let mut items = Vec::new();
    for row in q.build().fetch_all(db).await? {
        let time = DateTime::from_timestamp_micros(row.try_get("created_us")?)
            .ok_or(Error::Unavailable)?;
        let mut item = json!({"created_at":time});
        for name in [
            "id",
            "host",
            "level",
            "component",
            "message",
            "request_id",
            "client_request_id",
            "platform",
            "model",
        ] {
            item[name] = json!(row.try_get::<Option<String>, _>(name)?.unwrap_or_default());
        }
        for name in ["user_id", "api_key_id", "account_id"] {
            item[name] = json!(row.try_get::<Option<String>, _>(name)?);
        }
        let extra: Value =
            serde_json::from_str(row.try_get("extra")?).map_err(|_| Error::Unavailable)?;
        if extra.as_object().is_some_and(|v| !v.is_empty()) {
            item["extra"] = extra;
        }
        items.push(item);
    }
    let pages = (total / size + i64::from(total % size != 0)).max(1);
    Ok(json!({"items":items,"page":page,"page_size":size,"total":total,"pages":pages}))
}

// The caller holds one write transaction across authorization, deletion and audit.
pub(super) async fn cleanup(
    db: &mut SqliteConnection,
    filter: &Filter,
    actor: &str,
) -> Result<(i64, bool), Error> {
    let deleted = filter
        .query("DELETE")
        .build()
        .execute(&mut *db)
        .await?
        .rows_affected() as i64;
    let audit = sqlx::query("INSERT INTO ops_system_log_cleanup_audits(id,created_us,operator_id,conditions,deleted_rows) VALUES(?,?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(super::super::jobs::now_us())
        .bind(actor).bind(filter.conditions().to_string()).bind(deleted).execute(db).await;
    Ok((deleted, audit.is_ok()))
}
