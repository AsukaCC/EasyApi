use super::input::Rule;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Stored {
    id: String,
    name: String,
    description: Option<String>,
    enabled: bool,
    severity: String,
    metric_type: String,
    operator: String,
    threshold: f64,
    window_minutes: i64,
    sustained_minutes: i64,
    cooldown_minutes: i64,
    notify_email: bool,
    filters: Option<String>,
    last_triggered_us: Option<i64>,
    created_us: i64,
    updated_us: i64,
}

fn time(us: i64) -> Result<DateTime<Utc>, sqlx::Error> {
    DateTime::from_timestamp_micros(us)
        .ok_or_else(|| sqlx::Error::Protocol("alert timestamp out of range".into()))
}

impl Stored {
    fn response(self) -> Result<Value, sqlx::Error> {
        let mut data = json!({"id":self.id,"name":self.name,"description":self.description.unwrap_or_default(),
            "enabled":self.enabled,"severity":self.severity,"metric_type":self.metric_type,
            "operator":self.operator,"threshold":self.threshold,"window_minutes":self.window_minutes,
            "sustained_minutes":self.sustained_minutes,"cooldown_minutes":self.cooldown_minutes,
            "notify_email":self.notify_email,"created_at":time(self.created_us)?,"updated_at":time(self.updated_us)?});
        if let Some(Value::Object(filters)) = self
            .filters
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            && !filters.is_empty()
        {
            data["filters"] = Value::Object(filters);
        }
        if let Some(us) = self.last_triggered_us {
            data["last_triggered_at"] = json!(time(us)?);
        }
        Ok(data)
    }
}

pub(super) async fn list(db: &mut SqliteConnection) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_as::<_, Stored>("SELECT * FROM ops_alert_rules ORDER BY id DESC")
        .fetch_all(db)
        .await?
        .into_iter()
        .map(Stored::response)
        .collect()
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    id: Option<String>,
    r: Rule,
) -> Result<Option<Value>, sqlx::Error> {
    let query = if id.is_some() {
        "UPDATE ops_alert_rules SET name=?1,description=?2,enabled=?3,severity=?4,metric_type=?5,
         operator=?6,threshold=?7,window_minutes=?8,sustained_minutes=?9,cooldown_minutes=?10,
         notify_email=?11,filters=?12,updated_us=?13 WHERE id=?14 RETURNING *"
    } else {
        "INSERT INTO ops_alert_rules(name,description,enabled,severity,metric_type,operator,threshold,
         window_minutes,sustained_minutes,cooldown_minutes,notify_email,filters,updated_us,created_us,id)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?13,?14) RETURNING *"
    };
    sqlx::query_as::<_, Stored>(query)
        .bind(r.name)
        .bind(r.description)
        .bind(r.enabled)
        .bind(r.severity)
        .bind(r.metric_type)
        .bind(r.operator)
        .bind(r.threshold)
        .bind(r.window_minutes)
        .bind(r.sustained_minutes)
        .bind(r.cooldown_minutes)
        .bind(r.notify_email)
        .bind(r.filters)
        .bind(DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros())
        .bind(id.unwrap_or_else(|| uuid::Uuid::now_v7().to_string()))
        .fetch_optional(db)
        .await?
        .map(Stored::response)
        .transpose()
}
pub(super) async fn delete(db: &mut SqliteConnection, id: String) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM ops_alert_rules WHERE id=?")
        .bind(id)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
