use super::{SilenceInput, filter::Filter};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
use uuid::Uuid;

pub(super) fn now_us() -> i64 {
    DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}
fn time(us: i64) -> Result<DateTime<Utc>, sqlx::Error> {
    DateTime::from_timestamp_micros(us)
        .ok_or_else(|| sqlx::Error::Protocol("event timestamp out of range".into()))
}

#[derive(sqlx::FromRow)]
struct Event {
    id: String,
    rule_id: Option<String>,
    severity: String,
    status: String,
    title: Option<String>,
    description: Option<String>,
    metric_value: Option<f64>,
    threshold_value: Option<f64>,
    dimensions: Option<String>,
    fired_us: i64,
    resolved_us: Option<i64>,
    email_sent: bool,
    created_us: i64,
}
impl Event {
    fn response(self) -> Result<Value, sqlx::Error> {
        let mut data = json!({"id":self.id,"rule_id":self.rule_id.unwrap_or_default(),"severity":self.severity,"status":self.status,
            "title":self.title.unwrap_or_default(),"description":self.description.unwrap_or_default(),"fired_at":time(self.fired_us)?,
            "email_sent":self.email_sent,"created_at":time(self.created_us)?});
        if let Some(n) = self.metric_value {
            data["metric_value"] = json!(n)
        }
        if let Some(n) = self.threshold_value {
            data["threshold_value"] = json!(n)
        }
        if let Some(us) = self.resolved_us {
            data["resolved_at"] = json!(time(us)?)
        }
        if let Some(Value::Object(map)) = self
            .dimensions
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            && !map.is_empty()
        {
            data["dimensions"] = Value::Object(map)
        }
        Ok(data)
    }
}
pub(super) async fn list(db: &mut SqliteConnection, f: Filter) -> Result<Vec<Value>, sqlx::Error> {
    let mut q = QueryBuilder::<Sqlite>::new("SELECT * FROM ops_alert_events WHERE 1=1");
    for (clause, value) in [
        (" AND status=", f.status),
        (" AND severity=", f.severity),
        (" AND dimensions->>'platform'=", f.platform),
        (" AND dimensions->>'group_id'=", f.group_id),
    ] {
        if let Some(value) = value {
            q.push(clause).push_bind(value);
        }
    }
    if let Some(sent) = f.email_sent {
        q.push(" AND email_sent=").push_bind(sent);
    }
    if let Some((start, end)) = f.range {
        q.push(" AND fired_us>=")
            .push_bind(start)
            .push(" AND fired_us<")
            .push_bind(end);
    }
    if let Some((us, id)) = f.cursor {
        q.push(" AND (fired_us,id)<(")
            .push_bind(us)
            .push(",")
            .push_bind(id)
            .push(")");
    }
    q.push(" ORDER BY fired_us DESC,id DESC LIMIT ")
        .push_bind(f.limit);
    q.build_query_as::<Event>()
        .fetch_all(db)
        .await?
        .into_iter()
        .map(Event::response)
        .collect()
}
pub(super) async fn detail(
    db: &mut SqliteConnection,
    id: String,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_as::<_, Event>("SELECT * FROM ops_alert_events WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .map(Event::response)
        .transpose()
}
pub(super) async fn resolve(
    db: &mut SqliteConnection,
    id: String,
    status: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE ops_alert_events SET status=?,resolved_us=? WHERE id=?")
        .bind(status)
        .bind(now_us())
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn silence(
    db: &mut SqliteConnection,
    s: SilenceInput,
    actor: String,
) -> Result<Value, sqlx::Error> {
    let id = Uuid::now_v7().to_string();
    let now = now_us();
    sqlx::query("INSERT INTO ops_alert_silences(id,rule_id,platform,group_id,region,until_us,reason,created_by,created_us) VALUES(?,?,?,?,?,?,NULLIF(?,''),?,?)")
        .bind(&id).bind(&s.rule_id).bind(&s.platform).bind(&s.group_id).bind(&s.region).bind(s.until_us)
        .bind(&s.reason).bind(&actor).bind(now).execute(db).await?;
    let mut data = json!({"id":id,"rule_id":s.rule_id,"platform":s.platform,"until":time(s.until_us)?,"reason":s.reason,"created_by":actor,"created_at":time(now)?});
    if let Some(v) = s.group_id {
        data["group_id"] = json!(v)
    }
    if let Some(v) = s.region {
        data["region"] = json!(v)
    }
    Ok(data)
}
