use super::super::{Record, S3, delete, repo};
use super::{Fault, Schedule, Store};
use chrono::{DateTime, Days, Utc};
use std::time::SystemTime;
use uuid::Uuid;

impl Schedule {
    // Only completed records count towards either pool. Permanent archives have no finite slot.
    fn discard(
        &self,
        record: &mut Record,
        ordinary: &mut i64,
        finite: &mut i64,
        now: DateTime<Utc>,
    ) -> bool {
        if let Some(rule) = &mut record.monthly_archive {
            if rule.retain_count <= 0 {
                return false;
            }
            *finite += 1;
            if let Some(cfg) = &self.monthly_archive
                && cfg.enabled
                && cfg.retain_count > 0
            {
                rule.retain_count = cfg.retain_count;
            }
            return *finite > rule.retain_count;
        }
        *ordinary += 1;
        if self.retain_count > 0 && *ordinary > self.retain_count {
            return true;
        }
        self.retain_days > 0
            && DateTime::parse_from_rfc3339(&record.started_at)
                .ok()
                .and_then(|started| started.checked_add_days(Days::new(self.retain_days as u64)))
                .is_some_and(|end| end < now)
    }

    pub(in super::super) async fn cleanup(&self, store: &Store, s3: &S3) -> Result<(), Fault> {
        let owner = Uuid::new_v4().to_string();
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let records = repo::list(store, &mut tx).await?;
        let now = SystemTime::now().into();
        let (mut ordinary, mut finite) = (0, 0);
        let mut pending = Vec::new();
        for mut record in records.into_iter().filter(|r| r.status == "completed") {
            let limit = record.monthly_archive.as_ref().map(|a| a.retain_count);
            let remove = self.discard(&mut record, &mut ordinary, &mut finite, now);
            if record.monthly_archive.as_ref().map(|a| a.retain_count) != limit {
                sqlx::query("UPDATE backup_records SET envelope=? WHERE id=?")
                    .bind(repo::envelope(store, &record)?)
                    .bind(&record.id)
                    .execute(&mut *tx)
                    .await?;
            }
            if remove
                && record.restore_status != "running"
                && delete::claim(&mut tx, &record.id, &owner).await?
            {
                pending.push((record.id.clone(), record.object_keys()));
            }
        }
        tx.commit().await?;
        let mut failed = false;
        for (id, keys) in pending {
            // Processing an earlier record may have used up this reservation. Never delete an object
            // for a record another operation has since claimed.
            let renewed=sqlx::query("UPDATE backup_deletions SET expires_at=unixepoch()+2100 WHERE record_id=? AND owner=?")
                .bind(&id).bind(&owner).execute(&store.0).await?;
            if renewed.rows_affected() == 1 {
                failed |= delete::cleanup(store.clone(), id, owner.clone(), s3.clone(), keys)
                    .await
                    .is_err();
            }
        }
        if failed {
            return Err(Fault::Storage);
        }
        Ok(())
    }
}
