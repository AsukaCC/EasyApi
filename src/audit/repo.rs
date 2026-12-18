use super::{Error, ListParams, Store};
use chrono::DateTime;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite};

const FIELDS: &str = "id,created_us,actor_user_id,actor_email,actor_role,auth_method,credential_masked,action,method,path,request_id,client_ip,user_agent,status_code,latency_ms,extra";

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    created_us: i64,
    actor_user_id: Option<String>,
    actor_email: String,
    actor_role: String,
    auth_method: String,
    credential_masked: String,
    action: String,
    method: String,
    path: String,
    request_id: String,
    client_ip: String,
    user_agent: String,
    request_body: String,
    status_code: i64,
    latency_ms: i64,
    extra: String,
}
impl Row {
    fn response(self) -> Result<Value, Error> {
        let stamp = DateTime::from_timestamp_micros(self.created_us).ok_or(Error::Storage)?;
        let mut data = json!({"id":self.id,"created_at":stamp,"actor_email":self.actor_email,"actor_role":self.actor_role,
            "auth_method":self.auth_method,"credential_masked":self.credential_masked,"action":self.action,"method":self.method,
            "path":self.path,"request_id":self.request_id,"client_ip":self.client_ip,"user_agent":self.user_agent,
            "status_code":self.status_code,"latency_ms":self.latency_ms});
        if let Some(actor) = self.actor_user_id {
            data["actor_user_id"] = json!(actor);
        }
        if !self.request_body.is_empty() {
            data["request_body"] = json!(self.request_body);
        }
        if let Ok(Value::Object(extra)) = serde_json::from_str(&self.extra)
            && !extra.is_empty()
        {
            data["extra"] = Value::Object(extra);
        }
        Ok(data)
    }
}

fn filtered(select: &str, p: &ListParams<'_>) -> Result<QueryBuilder<'static, Sqlite>, Error> {
    let mut q = QueryBuilder::new(format!("{select} FROM audit_logs WHERE 1=1"));
    for (name, op, msg) in [
        ("start_time", ">=", "Invalid start_time, expect RFC3339"),
        ("end_time", "<=", "Invalid end_time, expect RFC3339"),
    ] {
        let raw = p.raw(name).trim();
        if !raw.is_empty() {
            let ts = DateTime::parse_from_rfc3339(raw).map_err(|_| Error::Invalid(msg))?;
            q.push(" AND created_us ")
                .push(op)
                .push(" ")
                .push_bind(ts.timestamp_micros());
        }
    }
    for name in ["actor_user_id", "auth_method", "method", "client_ip"] {
        let raw = p.raw(name).trim();
        if !raw.is_empty() {
            let v = match name {
                "actor_user_id" => uuid::Uuid::parse_str(raw)
                    .map_err(|_| Error::Invalid("Invalid actor_user_id"))?
                    .to_string(),
                "method" => raw.to_uppercase(),
                _ => raw.to_owned(),
            };
            q.push(" AND ").push(name).push("=").push_bind(v);
        }
    }
    for name in ["actor_email", "action", "q"] {
        let raw = p.raw(name).trim();
        if raw.is_empty() {
            continue;
        }
        let pattern = format!("(?i){}", regex::escape(raw));
        if name == "q" {
            q.push(" AND (path REGEXP ")
                .push_bind(pattern.clone())
                .push(" OR action REGEXP ")
                .push_bind(pattern.clone())
                .push(" OR actor_email REGEXP ")
                .push_bind(pattern)
                .push(")");
        } else {
            q.push(" AND ")
                .push(name)
                .push(" REGEXP ")
                .push_bind(pattern);
        }
    }
    match p.raw("success").trim() {
        "" => {}
        "true" => {
            q.push(" AND status_code<400");
        }
        _ => {
            q.push(" AND status_code>=400");
        }
    }
    Ok(q)
}
pub(super) async fn list(
    store: &Store,
    p: &ListParams<'_>,
    page: i64,
    size: i64,
) -> Result<(i64, Vec<Value>), Error> {
    let mut count = filtered("SELECT count(*)", p)?;
    let mut items = filtered(&format!("SELECT {FIELDS}, '' AS request_body"), p)?;
    items
        .push(" ORDER BY created_us DESC,id DESC LIMIT ")
        .push_bind(size)
        .push(" OFFSET ")
        .push_bind((page - 1) * size);
    let mut tx = store.0.begin().await?;
    let total = count.build_query_scalar().fetch_one(&mut *tx).await?;
    let rows = items.build_query_as::<Row>().fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok((
        total,
        rows.into_iter()
            .map(Row::response)
            .collect::<Result<_, _>>()?,
    ))
}
pub(super) async fn detail(store: &Store, id: uuid::Uuid) -> Result<Value, Error> {
    sqlx::query_as::<_, Row>(&format!(
        "SELECT {FIELDS},request_body FROM audit_logs WHERE id=?"
    ))
    .bind(id.to_string())
    .fetch_optional(&store.0)
    .await?
    .ok_or(Error::Missing)?
    .response()
}
