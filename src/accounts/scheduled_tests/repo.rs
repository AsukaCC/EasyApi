use super::{Error, Value, json};
use sqlx::{Row, SqliteConnection};
type Result<T> = std::result::Result<T, Error>;

#[derive(sqlx::FromRow)]
pub(super) struct Plan {
    pub id: String,
    pub account_id: String,
    pub model_id: String,
    pub cron_expression: String,
    pub enabled: bool,
    pub auto_recover: bool,
    pub max_results: i64,
    pub last_run_at: Option<String>,
    pub next_run_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}
impl Plan {
    pub(super) fn dto(&self) -> Value {
        json!({"id":self.id,"account_id":self.account_id,"model_id":self.model_id,"cron_expression":self.cron_expression,
            "enabled":self.enabled,"auto_recover":self.auto_recover,"max_results":self.max_results,"last_run_at":self.last_run_at,
            "next_run_at":self.next_run_at,"created_at":self.created_at,"updated_at":self.updated_at})
    }
}
pub(super) async fn insert(db: &mut SqliteConnection, p: &Plan) -> Result<()> {
    let n=sqlx::query("INSERT INTO scheduled_test_plans(id,account_id,model_id,cron_expression,enabled,auto_recover,max_results,next_run_at,created_at,updated_at)
        SELECT ?1,id,?3,?4,?5,?6,?7,?8,?9,?9 FROM managed_upstream_accounts WHERE id=?2 AND deleted_at IS NULL")
        .bind(&p.id).bind(&p.account_id).bind(&p.model_id).bind(&p.cron_expression).bind(p.enabled).bind(p.auto_recover).bind(p.max_results)
        .bind(&p.next_run_at).bind(&p.created_at).execute(db).await?;
    if n.rows_affected() == 0 {
        return Err(Error::Bad("account not found"));
    }
    Ok(())
}
pub(super) async fn find(db: &mut SqliteConnection, id: &str) -> Result<Option<Plan>> {
    Ok(
        sqlx::query_as("SELECT * FROM scheduled_test_plans WHERE id=? AND account_id IN (SELECT id FROM managed_upstream_accounts)")
            .bind(id)
            .fetch_optional(db)
            .await?,
    )
}
pub(super) async fn update(db: &mut SqliteConnection, p: &Plan) -> Result<()> {
    sqlx::query("UPDATE scheduled_test_plans SET model_id=?,cron_expression=?,enabled=?,auto_recover=?,max_results=?,next_run_at=?,updated_at=? WHERE id=?")
        .bind(&p.model_id).bind(&p.cron_expression).bind(p.enabled).bind(p.auto_recover).bind(p.max_results).bind(&p.next_run_at).bind(&p.updated_at).bind(&p.id).execute(db).await?;
    Ok(())
}
pub(super) async fn remove(db: &mut SqliteConnection, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM scheduled_test_plans WHERE id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn list(db: &mut SqliteConnection, account: &str) -> Result<Value> {
    let rows:Vec<Plan>=sqlx::query_as("SELECT * FROM scheduled_test_plans WHERE account_id=? AND account_id IN (SELECT id FROM managed_upstream_accounts) ORDER BY created_at COLLATE directory_time DESC,id DESC").bind(account).fetch_all(db).await?;
    Ok(if rows.is_empty() {
        Value::Null
    } else {
        Value::Array(rows.iter().map(Plan::dto).collect())
    })
}
pub(super) async fn results(
    db: &mut SqliteConnection,
    keys: &crate::auth::keys::Keys,
    id: &str,
    limit: i64,
) -> Result<Value> {
    let rows=sqlx::query("SELECT * FROM scheduled_test_results WHERE plan_id=? ORDER BY created_at COLLATE directory_time DESC,id DESC LIMIT ?").bind(id).bind(limit).fetch_all(db).await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let mut item = json!({"latency_ms":r.try_get::<i64,_>("latency_ms")?});
        for k in [
            "id",
            "plan_id",
            "status",
            "response_text",
            "error_message",
            "started_at",
            "finished_at",
            "created_at",
        ] {
            item[k] = r.try_get::<String, _>(k)?.into();
        }
        if let Some(blob) = r.try_get::<Option<Vec<u8>>, _>("legacy_output")? {
            let [text, error] = super::legacy::output(keys, id, r.try_get("id")?, &blob)?;
            item["response_text"] = text.into();
            item["error_message"] = error.into();
        }
        out.push(item);
    }
    Ok(if out.is_empty() {
        Value::Null
    } else {
        Value::Array(out)
    })
}
