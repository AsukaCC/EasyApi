use super::{Error, Result, Store};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};

use super::CleanupFilters;
impl CleanupFilters {
    fn dto(&self) -> Result<Value> {
        let mut fields = serde_json::to_value(self).map_err(|_| Error::Storage)?;
        fields
            .as_object_mut()
            .ok_or(Error::Storage)?
            .retain(|_, v| !v.is_null());
        if let Some(kind) = self.request_type {
            fields["request_type"] = json!(match kind {
                1 => "sync",
                2 => "stream",
                3 => "ws_v2",
                4 => "cyber",
                5 => "live",
                6 => "test",
                _ => "unknown",
            });
        }
        Ok(fields)
    }
}

fn stamp(us: i64) -> Result<DateTime<Utc>> {
    DateTime::from_timestamp_micros(us).ok_or(Error::Storage)
}

fn task(store: &Store, row: &SqliteRow) -> Result<Value> {
    let id: &str = row.try_get("id")?;
    let filters: CleanupFilters =
        serde_json::from_str(row.try_get("filters")?).map_err(|_| Error::Storage)?;
    let mut out = json!({"id":id,"status":row.try_get::<&str,_>("status")?, "filters":filters.dto()?,
        "created_by":row.try_get::<&str,_>("created_by")?, "deleted_rows":row.try_get::<i64,_>("deleted_rows")?,
        "created_at":stamp(row.try_get("created_us")?)?, "updated_at":stamp(row.try_get("updated_us")?)?});
    for (column, field) in [
        ("started_us", "started_at"),
        ("finished_us", "finished_at"),
        ("canceled_us", "canceled_at"),
    ] {
        if let Some(us) = row.try_get::<Option<i64>, _>(column)? {
            out[field] = json!(stamp(us)?);
        }
    }
    if let Some(actor) = row.try_get::<Option<&str>, _>("canceled_by")? {
        out["canceled_by"] = json!(actor);
    }
    if let Some(bytes) = row.try_get::<Option<&[u8]>, _>("error_envelope")? {
        let msg = store
            .archive_open(&format!("usage-cleanup/error/{id}"), bytes)
            .map_err(|_| Error::Storage)?;
        out["error_message"] = json!(std::str::from_utf8(&msg).map_err(|_| Error::Storage)?);
    }
    Ok(out)
}
pub(super) async fn check_source(db: &mut SqliteConnection) -> Result<()> {
    let ready: bool = sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM legacy_usage_manifest)
        AND NOT EXISTS(SELECT 1 FROM legacy_usage_cleanup_manifest)
        OR EXISTS(SELECT 1 FROM legacy_usage_manifest JOIN legacy_usage_cleanup_manifest USING(singleton,source_id))")
        .fetch_one(db).await?;
    if !ready {
        return Err(crate::usage_history::INCOMPLETE);
    }
    Ok(())
}

pub(super) async fn list(
    store: &Store,
    db: &mut SqliteConnection,
    page: i64,
    size: i64,
) -> Result<Value> {
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM usage_cleanup_tasks")
        .fetch_one(&mut *db)
        .await?;
    let rows = sqlx::query(
        "SELECT * FROM usage_cleanup_tasks ORDER BY created_us DESC,id DESC LIMIT ? OFFSET ?",
    )
    .bind(size)
    .bind((page - 1) * size)
    .fetch_all(db)
    .await?;
    let items: Vec<_> = rows
        .iter()
        .map(|row| task(store, row))
        .collect::<Result<_>>()?;
    let pages = ((total.saturating_sub(1)) / size + 1).max(1);
    Ok(json!({"items":items,"total":total,"page":page,"page_size":size,"pages":pages}))
}

pub(super) async fn cancel(db: &mut SqliteConnection, id: &str, actor: &str) -> Result<()> {
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let changed = sqlx::query("UPDATE usage_cleanup_tasks SET status='canceled', canceled_by=?1, canceled_us=?2, finished_us=?2, updated_us=?2, error_envelope=NULL WHERE id=?3 AND status IN ('pending','running')")
        .bind(actor).bind(now).bind(id).execute(&mut *db).await?;
    if changed.rows_affected() == 1 {
        sqlx::query("DELETE FROM usage_cleanup_cursors WHERE task_id=?")
            .bind(id)
            .execute(db)
            .await?;
        return Ok(());
    }
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM usage_cleanup_tasks WHERE id=?")
            .bind(id)
            .fetch_optional(db)
            .await?;
    match status.as_deref() {
        None => Err(Error::Http(
            404,
            "USAGE_CLEANUP_TASK_NOT_FOUND",
            "cleanup task not found",
        )),
        Some("canceled") => Ok(()),
        Some(_) => Err(Error::Http(
            409,
            "USAGE_CLEANUP_CANCEL_CONFLICT",
            "cleanup task cannot be canceled in current status",
        )),
    }
}

#[cfg(feature = "legacy-postgres")]
mod legacy;

pub(super) async fn insert(
    store: &Store,
    db: &mut SqliteConnection,
    actor: &str,
    filters: &CleanupFilters,
    now: i64,
) -> Result<Value> {
    let archive = super::super::repo::source(db).await?;
    let source = if archive {
        Some(
            sqlx::query_scalar::<_, String>(
                "SELECT source_id FROM legacy_usage_manifest WHERE singleton=1",
            )
            .fetch_one(&mut *db)
            .await?,
        )
    } else {
        None
    };
    let account = filters
        .account_id
        .as_deref()
        .and_then(crate::store::storage_uuid);
    let filters = serde_json::to_string(filters).map_err(|_| Error::Storage)?;
    let row=sqlx::query("INSERT INTO usage_cleanup_tasks(id,source_id,status,created_by,filters,created_us,updated_us) VALUES(?1,?2,'pending',?3,?4,?5,?5) RETURNING *")
        .bind(uuid::Uuid::now_v7().to_string()).bind(&source).bind(actor).bind(filters).bind(now).fetch_one(&mut *db).await?;
    if let Some(account) = account {
        let scope = super::super::repo::AccountScope::lookup(db, &account, archive).await?;
        sqlx::query(
            "INSERT INTO usage_cleanup_account_scope(task_id,local_id,archive_id) VALUES(?,?,?)",
        )
        .bind(row.try_get::<&str, _>("id")?)
        .bind(scope.local_id)
        .bind(scope.archive_id)
        .execute(db)
        .await?;
    }
    task(store, &row)
}
