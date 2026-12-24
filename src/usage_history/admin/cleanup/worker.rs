use super::super::repo::AccountScope;
use super::{CleanupFilters, Error, Result, Store, Tz, repo};
use crate::usage_history;
use chrono::{DateTime, Utc};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
use std::time::{Duration, SystemTime};
fn now() -> i64 {
    DateTime::<Utc>::from(SystemTime::now()).timestamp_micros()
}

#[derive(sqlx::FromRow)]
struct Claim {
    id: String,
    source_id: Option<String>,
    started_us: i64,
    filters: String,
}
async fn claim(store: &Store) -> Result<Option<Claim>> {
    let at = now();
    let stale = at.saturating_sub(
        store
            .8
            .usage_cleanup
            .task_timeout_seconds
            .saturating_mul(1_000_000),
    );
    let available:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM usage_cleanup_tasks WHERE status='pending' OR (status='running' AND started_us<?))")
        .bind(stale).fetch_one(&store.0).await?;
    if !available {
        return Ok(None);
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    repo::check_source(&mut tx).await?;
    let archive = super::super::repo::source(&mut tx).await?;
    let source: Option<String> = if archive {
        Some(
            sqlx::query_scalar("SELECT source_id FROM legacy_usage_manifest WHERE singleton=1")
                .fetch_one(&mut *tx)
                .await?,
        )
    } else {
        None
    };
    let task=sqlx::query_as("UPDATE usage_cleanup_tasks SET status='running', started_us=?1,updated_us=?1,finished_us=NULL,error_envelope=NULL WHERE id=(
        SELECT id FROM usage_cleanup_tasks WHERE source_id IS ?2 AND (status='pending' OR (status='running' AND started_us<?3))
        ORDER BY created_us,id LIMIT 1) RETURNING id,source_id,started_us,filters")
        .bind(at).bind(source).bind(stale).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    Ok(task)
}
impl CleanupFilters {
    fn target_query(
        &self,
        archive: bool,
        scope: Option<&AccountScope>,
        after: Option<&(i64, String)>,
        wrap: bool,
        limit: i64,
    ) -> Result<QueryBuilder<'_, Sqlite>> {
        let mut q = QueryBuilder::new(
            "INSERT INTO temp.usage_cleanup_targets SELECT m.id,m.measured_us,CASE WHEN m.system_test THEN 2 ELSE m.archived END FROM admin_request_rows m WHERE m.archived<=",
        );
        q.push_bind(archive)
            .push(" AND m.measured_us>=")
            .push_bind(
                self.start_time.timestamp_micros()
                    + i64::from(self.start_time.timestamp_subsec_nanos() % 1000 != 0),
            )
            .push(" AND m.measured_us<=")
            .push_bind(self.end_time.timestamp_micros());
        for (col, value) in [
            ("m.user_id", self.user_id.as_deref()),
            ("m.key_id", self.api_key_id.as_deref()),
            ("m.group_id", self.group_id.as_deref()),
        ] {
            if let Some(value) = value {
                let id = crate::store::storage_uuid(value).ok_or(Error::Http(
                    400,
                    "",
                    "invalid cleanup entity ID",
                ))?;
                q.push(" AND ").push(col).push("=").push_bind(id);
            }
        }
        if let Some(account) = scope {
            account.filter(&mut q);
        }
        if let Some(model) = self
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            q.push(" AND m.raw_model=").push_bind(model);
        }
        if let Some(kind) = self.request_type {
            match kind {
                1..=3 => {
                    q.push(" AND m.kind=")
                        .push_bind(["sync", "stream", "ws_v2"][kind as usize - 1]);
                }
                v => {
                    q.push(" AND m.raw_kind=")
                        .push_bind(if matches!(v, 4..=6) { v } else { 0 });
                }
            }
        } else if let Some(stream) = self.stream {
            q.push(" AND m.raw_stream=").push_bind(stream);
        }
        if let Some(billing) = self.billing_type {
            q.push(" AND m.billing_type=").push_bind(billing);
        }
        if let Some((time, id)) = after {
            let condition = if wrap {
                " AND (m.measured_us,m.id)<=("
            } else {
                " AND (m.measured_us,m.id)>("
            };
            q.push(condition)
                .push_bind(*time)
                .push(",")
                .push_bind(id.clone())
                .push(")");
        }
        q.push(" ORDER BY m.measured_us,m.id LIMIT ")
            .push_bind(limit);
        Ok(q)
    }
}

pub(in crate::usage_history::admin) async fn prepare_targets(
    db: &mut SqliteConnection,
) -> Result<()> {
    sqlx::query("CREATE TEMP TABLE IF NOT EXISTS usage_cleanup_targets(id TEXT PRIMARY KEY,measured_us INTEGER NOT NULL,archived INTEGER NOT NULL) WITHOUT ROWID").execute(&mut *db).await?;
    sqlx::query("DELETE FROM temp.usage_cleanup_targets")
        .execute(&mut *db)
        .await?;
    Ok(())
}

pub(in crate::usage_history::admin) async fn remove(
    db: &mut SqliteConnection,
    archive: bool,
    zone: Tz,
) -> Result<()> {
    if archive {
        sqlx::query("INSERT OR IGNORE INTO removed_usage_charges(key_id,user_id,request_id)
            SELECT m.key_id,m.user_id,m.doc->>'request_id' FROM legacy_usage_history m JOIN temp.usage_cleanup_targets t USING(id)
            WHERE t.archived=1 AND m.key_id IS NOT NULL AND (m.doc->>'request_id' GLOB 'grok_audio:*' OR m.doc->>'request_id' GLOB 'grok_realtime:*' OR m.doc->>'request_id' GLOB 'grok-video:*')")
            .execute(&mut *db).await?;
        sqlx::query("DELETE FROM legacy_usage_history WHERE id IN (SELECT id FROM temp.usage_cleanup_targets WHERE archived=1)").execute(&mut *db).await?;
    }
    sqlx::query("DELETE FROM system_test_requests WHERE id IN (SELECT id FROM temp.usage_cleanup_targets WHERE archived=2) AND measured_us IS NOT NULL").execute(&mut *db).await?;
    sqlx::query("INSERT INTO native_usage_removed SELECT id FROM temp.usage_cleanup_targets WHERE archived=0")
        .execute(&mut *db).await?;
    for source in super::super::repo::sources(archive) {
        let first: Option<i64> = sqlx::query_scalar(
            "SELECT min(measured_us) FROM temp.usage_cleanup_targets WHERE archived=?",
        )
        .bind(source)
        .fetch_one(&mut *db)
        .await?;
        if let Some(at) = first {
            super::super::group_summary::rollup::Tables::new(source)
                .invalidate(db, at, zone)
                .await?;
        }
    }
    sqlx::query(
        "DELETE FROM usage_cost_events WHERE id IN (SELECT id FROM temp.usage_cleanup_targets WHERE archived<>2)",
    )
    .execute(&mut *db)
    .await?;
    Ok(())
}

async fn batch(store: &Store, task: &Claim, filters: &CleanupFilters, zone: Tz) -> Result<bool> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let owned:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM usage_cleanup_tasks WHERE id=? AND started_us=? AND status='running')").bind(&task.id).bind(task.started_us).fetch_one(&mut *tx).await?;
    if !owned {
        return Ok(false);
    }
    let archive = task.source_id.is_some();
    let bound:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation i LEFT JOIN legacy_usage_manifest m USING(singleton) WHERE i.singleton=1 AND i.native_dispatch=? AND m.source_id IS ?)")
        .bind(!archive).bind(&task.source_id).fetch_one(&mut *tx).await?;
    if !bound {
        return Err(usage_history::INCOMPLETE);
    }
    let account = match filters.account_id.as_deref() {
        None => None,
        Some(raw) => {
            let id = crate::store::storage_uuid(raw).ok_or(Error::Http(
                400,
                "",
                "invalid cleanup entity ID",
            ))?;
            let saved: Option<AccountScope> = sqlx::query_as(
                "SELECT local_id,archive_id FROM usage_cleanup_account_scope WHERE task_id=?",
            )
            .bind(&task.id)
            .fetch_optional(&mut *tx)
            .await?;
            Some(match saved {
                Some(mut scope) => {
                    scope.local_id = scope
                        .local_id
                        .as_deref()
                        .map(|id| crate::store::storage_uuid(id).ok_or(Error::Storage))
                        .transpose()?;
                    scope
                }
                None if archive => AccountScope::from_original(&mut tx, &id).await?,
                None => AccountScope {
                    local_id: Some(id),
                    archive_id: None,
                },
            })
        }
    };
    let limit = store.8.usage_cleanup.batch_size;
    prepare_targets(&mut tx).await?;
    let cursor: Option<(i64, String)> =
        sqlx::query_as("SELECT measured_us,receipt_id FROM usage_cleanup_cursors WHERE task_id=?")
            .bind(&task.id)
            .fetch_optional(&mut *tx)
            .await?;
    let mut count = filters
        .target_query(archive, account.as_ref(), cursor.as_ref(), false, limit)?
        .build()
        .execute(&mut *tx)
        .await?
        .rows_affected() as i64;
    // A receipt may settle behind the cursor between batches. Revisit that prefix before finishing.
    let mut wrapped = false;
    if let Some(previous) = &cursor
        && count < limit
    {
        let added = filters
            .target_query(
                archive,
                account.as_ref(),
                Some(previous),
                true,
                limit - count,
            )?
            .build()
            .execute(&mut *tx)
            .await?
            .rows_affected() as i64;
        count += added;
        wrapped = added > 0;
    }
    if count > 0 {
        remove(&mut tx, archive, zone).await?;
    }
    let done = count < limit;
    if done {
        sqlx::query("DELETE FROM usage_cleanup_cursors WHERE task_id=?")
            .bind(&task.id)
            .execute(&mut *tx)
            .await?;
    } else {
        let mut last = QueryBuilder::new("INSERT OR REPLACE INTO usage_cleanup_cursors SELECT ");
        last.push_bind(&task.id)
            .push(",measured_us,id FROM temp.usage_cleanup_targets");
        if let Some((time, id)) = cursor.as_ref().filter(|_| wrapped) {
            last.push(" WHERE (measured_us,id)<=(")
                .push_bind(*time)
                .push(",")
                .push_bind(id)
                .push(")");
        }
        last.push(" ORDER BY measured_us DESC,id DESC LIMIT 1")
            .build()
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE usage_cleanup_tasks SET deleted_rows=deleted_rows+?1,status=CASE WHEN ?2 THEN 'succeeded' ELSE 'running' END,
        updated_us=?3,finished_us=CASE WHEN ?2 THEN ?3 END WHERE id=?4")
        .bind(count).bind(done).bind(now()).bind(&task.id).execute(&mut *tx).await?;
    if done && store.8.dashboard_aggregation.enabled {
        super::super::aggregation::recompute_after_cleanup(
            &mut tx,
            archive,
            zone,
            filters.start_time.timestamp_micros(),
            filters.end_time.timestamp_micros(),
        )
        .await?;
    }
    sqlx::query("DELETE FROM temp.usage_cleanup_targets")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    if done {
        store.8.group_usage_wake.notify_one();
    }
    Ok(!done)
}
async fn execute(store: &Store, task: &Claim, zone: Tz) -> Result<()> {
    let filters: CleanupFilters =
        serde_json::from_str(&task.filters).map_err(|_| Error::Storage)?;
    if filters.missing_range() {
        return Err(Error::Http(400, "", "cleanup filters missing time range"));
    }
    while batch(store, task, &filters, zone).await? {
        tokio::task::yield_now().await;
    }
    Ok(())
}
async fn run_one(store: &Store, zone: Tz) -> Result<()> {
    let Some(task) = claim(store).await? else {
        return Ok(());
    };
    let timeout = Duration::from_secs(store.8.usage_cleanup.task_timeout_seconds as u64);
    if let Ok(Err(err)) = tokio::time::timeout(timeout, execute(store, &task, zone)).await {
        let message = match err {
            Error::Http(_, _, msg) => msg,
            _ => "usage cleanup batch failed",
        };
        let envelope = store
            .archive_seal(
                &format!("usage-cleanup/error/{}", task.id),
                message.as_bytes(),
            )
            .map_err(|_| Error::Storage)?;
        sqlx::query("UPDATE usage_cleanup_tasks SET status='failed',updated_us=?1,finished_us=?1,error_envelope=?2 WHERE id=?3 AND status='running' AND started_us=?4")
            .bind(now()).bind(envelope).bind(&task.id).bind(task.started_us).execute(&store.0).await?;
    }
    Ok(())
}
impl Store {
    pub async fn run_usage_cleanup(&self, zone: Tz) {
        let cfg = self.8.usage_cleanup;
        if !cfg.enabled {
            return;
        }
        loop {
            if run_one(self, zone).await.is_err() {
                self.log_warning("usage.cleanup", "Usage cleanup scan deferred");
            }
            tokio::select! {
                _=tokio::time::sleep(Duration::from_secs(cfg.worker_interval_seconds as u64))=>{},
                _=self.8.usage_cleanup_wake.notified()=>{}
            }
        }
    }
}
