mod objects;
mod queue;

use super::{archive::open_copy, prompt_cache::Cache, stage::Stage};
use anyhow::{Context, Result, ensure};
use easyapi::legacy_image_task::{LegacyImageTask, valid_id};
use serde::Serialize;
use sqlx::Connection;
use std::path::Path;

#[derive(Default, Serialize)]
pub(super) struct Audit {
    redis_supplied: bool,
    request_snapshot_supplied: bool,
    messages: u64,
    trimmed_pending: u64,
    #[serde(skip)]
    framed: u64,
    expired_during_scan: u64,
    duplicate_records: u64,
    expired_before_install: u64,
    restored: u64,
    ready_to_dispatch: u64,
    held_active: u64,
    source_objects_missing: u64,
    memory_only_requests: u64,
    restored_requests: u64,
    queue_ids_without_record: u64,
}

impl Stage {
    pub(super) async fn collect_image_cache(&mut self, cache: Option<&mut Cache>) -> Result<()> {
        let mut audit = Audit::default();
        if let Some(cache) = cache {
            audit.redis_supplied = true;
            self.collect_image_queue(cache, &mut audit).await?;
            let objects = objects::Objects::open()?;
            audit.request_snapshot_supplied = objects.is_some();
            let mut exact = None;
            let mut cursor = 0;
            loop {
                let (next, keys) = cache.scan_keys("image_task:*", cursor).await?;
                for key in keys {
                    let Some((end, raw)) =
                        cache.expiring_string(&key, 32 << 20, &mut exact).await?
                    else {
                        audit.expired_during_scan += 1;
                        continue;
                    };
                    let row: LegacyImageTask = serde_json::from_slice(&raw)
                        .ok()
                        .context("invalid historical image task record")?;
                    row.validate(
                        key.strip_prefix("image_task:")
                            .context("invalid image record key")?,
                    )?;
                    let body=match row.object_id()? {
                        Some(id) if row.status!="completed"=>objects.as_ref().context("supply the read-only image-tasks object snapshot for outstanding image requests")?.read(id)?,
                        _=>None,
                    };
                    let n = audit.framed;
                    self.write_frame(&format!("image-expiry:{n}"), &end.to_be_bytes())?;
                    self.write_document(&format!("image-record:{n}"), &raw)?;
                    self.write_document(
                        &format!("image-request:{n}"),
                        body.as_ref().map_or(&[][..], |b| b.as_slice()),
                    )?;
                    audit.framed += 1;
                }
                if next == 0 {
                    break;
                }
                cursor = next;
            }
        }
        self.image_cache_audit = Some(audit);
        Ok(())
    }

    pub(super) async fn install_image_cache(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let mut audit = self
            .image_cache_audit
            .take()
            .context("missing image task inventory")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        sqlx::query("CREATE TEMP TABLE image_queue_snapshot(id TEXT PRIMARY KEY)")
            .execute(&mut *tx)
            .await?;
        sqlx::query("CREATE TEMP TABLE image_record_snapshot(id TEXT PRIMARY KEY,record_tag BLOB,request_tag BLOB,expiry_ms INTEGER)").execute(&mut *tx).await?;
        for n in 0..audit.messages {
            let raw = self.read_frame(&format!("image-message:{n}"))?;
            let id = std::str::from_utf8(&raw)
                .ok()
                .context("invalid staged queue identity")?;
            sqlx::query("INSERT INTO image_queue_snapshot VALUES(?) ON CONFLICT(id) DO NOTHING")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        for n in 0..audit.framed {
            let end = i64::from_be_bytes(
                self.read_frame(&format!("image-expiry:{n}"))?
                    .as_slice()
                    .try_into()?,
            );
            let raw = self.read_document(&format!("image-record:{n}"))?;
            let body = self.read_document(&format!("image-request:{n}"))?;
            let row: LegacyImageTask = serde_json::from_slice(&raw)
                .ok()
                .context("invalid staged image task")?;
            let record_tag = self.tag(b"image-task-record", &raw);
            let request_tag = self.tag(b"image-task-request", &body);
            let inserted = sqlx::query(
                "INSERT INTO image_record_snapshot VALUES(?,?,?,?) ON CONFLICT(id) DO NOTHING",
            )
            .bind(&row.id)
            .bind(&record_tag)
            .bind(&request_tag)
            .bind(end)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if inserted == 0 {
                let same:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM image_record_snapshot WHERE id=? AND record_tag=? AND request_tag=? AND expiry_ms=?)")
                    .bind(&row.id).bind(record_tag).bind(request_tag).bind(end).fetch_one(&mut *tx).await?;
                ensure!(same, "conflicting historical image records");
                audit.duplicate_records += 1;
                continue;
            }
            let expired: bool =
                sqlx::query_scalar("SELECT ?<=CAST(unixepoch('subsec')*1000 AS INTEGER)")
                    .bind(end)
                    .fetch_one(&mut *tx)
                    .await?;
            if expired {
                audit.expired_before_install += 1;
                continue;
            }
            let queued: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM image_queue_snapshot WHERE id=?)")
                    .bind(&row.id)
                    .fetch_one(&mut *tx)
                    .await?;
            let now: i64 = sqlx::query_scalar("SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)")
                .fetch_one(&mut *tx)
                .await?;
            if end <= now {
                audit.expired_before_install += 1;
                continue;
            }
            let ready = store
                .import_legacy_image_task(
                    &mut tx,
                    &row,
                    end,
                    (!body.is_empty()).then_some(body.as_slice()),
                    queued,
                )
                .await?;
            audit.restored += 1;
            audit.ready_to_dispatch += u64::from(ready);
            audit.held_active +=
                u64::from(matches!(row.status.as_str(), "queued" | "processing") && !ready);
            audit.restored_requests += u64::from(!body.is_empty());
            if row.status != "completed" && body.is_empty() {
                if row.payload_key.is_empty() {
                    audit.memory_only_requests += 1
                } else {
                    audit.source_objects_missing += 1
                }
            }
        }
        audit.queue_ids_without_record=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM image_queue_snapshot q WHERE NOT EXISTS(SELECT 1 FROM image_record_snapshot r WHERE q.id=r.id)").fetch_one(&mut *tx).await?.try_into()?;
        let (tasks,bodies):(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM image_tasks t JOIN image_record_snapshot r USING(id)),(SELECT count(*) FROM legacy_image_requests b JOIN image_record_snapshot r ON b.task_id=r.id)").fetch_one(&mut *tx).await?;
        ensure!(
            u64::try_from(tasks)? == audit.restored
                && u64::try_from(bodies)? == audit.restored_requests
                && audit.restored + audit.duplicate_records + audit.expired_before_install
                    == audit.framed,
            "candidate image inventory differs from snapshot"
        );
        tx.commit().await?;
        self.image_cache_audit = Some(audit);
        Ok(())
    }
}
