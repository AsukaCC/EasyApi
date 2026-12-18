use super::{Fault, config::Config, events, scanner::Verdict, transcript};
use crate::{
    Store,
    settings::{
        risk_control::{Body, CheckInput},
        smtp,
    },
};
use serde_json::Value;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Notify, Semaphore};
use uuid::Uuid;

pub(super) struct Runtime {
    admissions: Arc<Semaphore>,
    pub wake: Notify,
    pub enqueued: AtomicU64,
    pub dropped: AtomicU64,
    pub worker: Mutex<WorkerStats>,
}
#[derive(Clone, Default)]
pub(super) struct WorkerStats {
    pub config_version: i64,
    pub config: Option<Arc<Config>>,
    pub master: bool,
    pub loaded_at: Option<String>,
    pub active: usize,
    pub processed: u64,
    pub failed: u64,
    pub heartbeat: Option<String>,
    pub last_processed: Option<String>,
    pub error: &'static str,
}
impl Default for Runtime {
    fn default() -> Self {
        Self {
            admissions: Arc::new(Semaphore::new(128)),
            wake: Default::default(),
            enqueued: Default::default(),
            dropped: Default::default(),
            worker: Default::default(),
        }
    }
}
impl Runtime {
    pub async fn drain(&self) {
        // The HTTP listener has already stopped accepting requests.
        let _permits = self.admissions.acquire_many(128).await;
    }
}
pub(super) fn aad(id: &str) -> String {
    format!("prompt_audit:transient_payload:{id}")
}

pub(super) fn enqueue(
    store: &Store,
    cfg: &Config,
    input: CheckInput<'_>,
    body: Body<'_>,
    protocol: &str,
    stage: &str,
) {
    let queue = &store.18.queue;
    let Ok(slot) = queue.admissions.clone().try_acquire_owned() else {
        queue.dropped.fetch_add(1, Ordering::Relaxed);
        return;
    };
    if !cfg
        .endpoints
        .iter()
        .any(|ep| ep.fields.enabled && ep.token(store).is_ok())
    {
        queue.dropped.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let (regions, count) = transcript::regions(body, false);
    if regions.is_empty() {
        return;
    }
    let parts: Vec<_> = regions.into_iter().map(|r| r.into_owned()).collect();
    let snapshot = events::snapshot(input, protocol, stage, count);
    let version = cfg.config_version;
    let capacity = cfg.policy.queue_capacity;
    let store = store.clone();
    tokio::spawn(async move {
        let _slot = slot;
        let queued = tokio::time::timeout(
            Duration::from_secs(2),
            admit(&store, snapshot, parts, version, capacity),
        )
        .await;
        let rt = &store.18.queue;
        match queued {
            Ok(Ok(true)) => {
                rt.enqueued.fetch_add(1, Ordering::Relaxed);
                rt.wake.notify_one();
            }
            _ => {
                rt.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
}
async fn admit(
    store: &Store,
    mut snapshot: Value,
    parts: Vec<String>,
    version: i64,
    capacity: i64,
) -> Result<bool, Fault> {
    let text = parts.join("\n\n");
    events::summarize(&mut snapshot, &text);
    let scan = parts.join(transcript::PRIORITY);
    let job = Uuid::now_v7().to_string();
    let blob =
        smtp::seal_setting(store, aad(&job).as_bytes(), &scan).map_err(|_| Fault::Storage)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    events::names(&mut tx, &mut snapshot).await?;
    let inserted=sqlx::query("INSERT INTO prompt_audit_jobs(id,mode,status,config_version,max_attempts,snapshot,created_at,next_attempt_at)
        SELECT ?,'async_audit','queued',?,3,?,?,unixepoch()
        WHERE (SELECT COUNT(*) FROM prompt_audit_jobs WHERE status IN ('staging','queued','retry','processing')) < ?
        AND EXISTS (SELECT 1 FROM panel_settings p JOIN prompt_audit_config c USING(singleton)
          WHERE p.singleton=1 AND p.risk_control_enabled AND json_extract(c.config,'$.enabled')
            AND NOT json_extract(c.config,'$.blocking_enabled') AND json_extract(c.config,'$.config_version')=?)")
        .bind(&job).bind(version).bind(snapshot.to_string()).bind(events::timestamp()).bind(capacity).bind(version)
        .execute(&mut *tx).await?.rows_affected();
    if inserted == 0 {
        return Ok(false);
    }
    sqlx::query("INSERT INTO prompt_audit_payloads(job_id,ciphertext,expires_at) VALUES(?,?,unixepoch()+1800)")
        .bind(job).bind(blob).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(true)
}

#[derive(sqlx::FromRow)]
pub(super) struct Job {
    pub id: String,
    pub claim_version: i64,
    pub config_version: i64,
    pub snapshot: String,
    attempts: i64,
    max_attempts: i64,
}
pub(super) async fn ready(store: &Store) -> Result<bool, Fault> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM prompt_audit_jobs WHERE status IN ('queued','retry') AND next_attempt_at<=unixepoch())")
        .fetch_one(&store.0).await?)
}
pub(super) async fn claim(store: &Store) -> Result<Option<Job>, Fault> {
    Ok(sqlx::query_as("UPDATE prompt_audit_jobs SET status='processing',claim_version=claim_version+1,attempts=attempts+1,lease_at=unixepoch()
        WHERE id=(SELECT id FROM prompt_audit_jobs WHERE status IN ('queued','retry') AND next_attempt_at<=unixepoch() ORDER BY next_attempt_at,id LIMIT 1)
        RETURNING id,claim_version,config_version,snapshot,attempts,max_attempts").fetch_optional(&store.0).await?)
}
impl Job {
    pub async fn payload(
        &self,
        store: &Store,
    ) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, Fault> {
        let blob:Option<Vec<u8>>=sqlx::query_scalar("SELECT ciphertext FROM prompt_audit_payloads WHERE job_id=? AND expires_at>unixepoch() AND (source_expiry_ms IS NULL OR source_expiry_ms>CAST(unixepoch('subsec')*1000 AS INTEGER))")
            .bind(&self.id).fetch_optional(&store.0).await?;
        Ok(blob.and_then(|b| smtp::open_setting(store, aad(&self.id).as_bytes(), &b).ok()))
    }
    pub async fn renew(&self, store: &Store) -> Result<bool, Fault> {
        Ok(sqlx::query("UPDATE prompt_audit_jobs SET lease_at=unixepoch() WHERE id=? AND status='processing' AND claim_version=?")
            .bind(&self.id).bind(self.claim_version).execute(&store.0).await?.rows_affected()==1)
    }
    pub async fn finish(
        &self,
        store: &Store,
        scan: &str,
        finding: events::Finding,
        keep_pass: bool,
    ) -> Result<(), Fault> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let updated=sqlx::query("UPDATE prompt_audit_jobs SET status='done',lease_at=NULL,last_error_code='' WHERE id=? AND status='processing' AND claim_version=?")
            .bind(&self.id).bind(self.claim_version).execute(&mut *tx).await?.rows_affected();
        if updated != 1 {
            return Err(Fault::Storage);
        }
        if keep_pass || finding.result.verdict != Verdict::Pass {
            let snapshot = serde_json::from_str(&self.snapshot).map_err(|_| Fault::Storage)?;
            let text = scan.replace(transcript::PRIORITY, "\n\n");
            events::insert_event(
                store,
                &mut tx,
                &self.id,
                self.config_version,
                snapshot,
                &text,
                finding,
            )
            .await?;
        }
        sqlx::query("DELETE FROM prompt_audit_payloads WHERE job_id=?")
            .bind(&self.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn fail(
        &self,
        store: &Store,
        code: &'static str,
        retryable: bool,
    ) -> Result<(), Fault> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let retry = retryable && self.attempts < self.max_attempts;
        let delay = match self.attempts {
            1 => 5,
            2 => 30,
            _ => 120,
        };
        let updated=sqlx::query("UPDATE prompt_audit_jobs SET status=?,lease_at=NULL,last_error_code=?,next_attempt_at=unixepoch()+?
            WHERE id=? AND status='processing' AND claim_version=?").bind(if retry{"retry"}else{"failed"}).bind(code).bind(delay)
            .bind(&self.id).bind(self.claim_version).execute(&mut *tx).await?.rows_affected();
        if updated != 1 {
            return Err(Fault::Storage);
        }
        if !retry {
            sqlx::query("DELETE FROM prompt_audit_payloads WHERE job_id=?")
                .bind(&self.id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

pub(super) async fn reclaim(store: &Store) -> Result<(), Fault> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    // Native admission is atomic. A legacy staging job that never reached
    // publish must age out under the same two-minute timeout as the Go worker.
    sqlx::query("UPDATE prompt_audit_jobs SET status='failed',last_error_code='staging_timeout'
        WHERE id IN (SELECT j.id FROM prompt_audit_jobs j JOIN prompt_audit_job_origins o ON o.job_id=j.id
        WHERE j.status='staging' AND unixepoch(o.updated)<unixepoch()-120 ORDER BY o.updated,j.id LIMIT 100)")
        .execute(&mut *tx).await?;
    let reclaimed:Vec<(String,String)>=sqlx::query_as(
        "UPDATE prompt_audit_jobs SET status=CASE WHEN attempts<max_attempts THEN 'retry' ELSE 'failed' END,
         lease_at=NULL,next_attempt_at=unixepoch(),last_error_code='processing_lease_expired'
         WHERE id IN (SELECT id FROM prompt_audit_jobs WHERE status='processing' AND lease_at<unixepoch()-90 ORDER BY lease_at,id LIMIT 100)
         RETURNING id,status"
    ).fetch_all(&mut *tx).await?;
    for (id, status) in reclaimed {
        if status == "failed" {
            sqlx::query("DELETE FROM prompt_audit_payloads WHERE job_id=?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    sqlx::query("DELETE FROM prompt_audit_payloads WHERE expires_at<=unixepoch() OR source_expiry_ms<=CAST(unixepoch('subsec')*1000 AS INTEGER)")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    // A crashed worker may come back after a replacement has acquired the job.
    // Only the current lease may alter the retry schedule or discard the ciphertext.
    #[tokio::test]
    async fn expired_claim_cannot_remove_reclaimed_payload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.sqlite");
        let store = Store::open(&path).await.unwrap();
        sqlx::query("INSERT INTO prompt_audit_jobs(id,mode,status,config_version,max_attempts,snapshot,created_at) VALUES('example','async_audit','queued',4,3,'{}',?)")
            .bind(events::timestamp()).execute(&store.0).await.unwrap();
        let blob = smtp::seal_setting(&store, aad("example").as_bytes(), "synthetic transcript")
            .ok()
            .unwrap();
        sqlx::query("INSERT INTO prompt_audit_payloads(job_id,ciphertext,expires_at) VALUES('example',?,unixepoch()+1800)")
            .bind(blob).execute(&store.0).await.unwrap();
        let original = claim(&store).await.ok().flatten().unwrap();
        assert!(claim(&store).await.ok().unwrap().is_none());
        sqlx::query("UPDATE prompt_audit_jobs SET lease_at=unixepoch()-91 WHERE id='example'")
            .execute(&store.0)
            .await
            .unwrap();
        drop(store);
        let store = Store::open(&path).await.unwrap();
        assert!(reclaim(&store).await.is_ok());
        let next = claim(&store).await.ok().flatten().unwrap();
        assert_eq!(next.attempts, 2);
        assert!(next.claim_version > original.claim_version);
        assert!(
            original
                .fail(&store, "payload_missing", false)
                .await
                .is_err()
        );
        let text = next.payload(&store).await.ok().flatten().unwrap();
        assert_eq!(&text[..], b"synthetic transcript");
        assert!(
            next.fail(&store, "prompt_guard_unavailable", true)
                .await
                .is_ok()
        );
        assert!(claim(&store).await.ok().unwrap().is_none());
        sqlx::query("UPDATE prompt_audit_jobs SET next_attempt_at=unixepoch() WHERE id='example'")
            .execute(&store.0)
            .await
            .unwrap();
        let final_claim = claim(&store).await.ok().flatten().unwrap();
        assert!(
            final_claim
                .fail(&store, "prompt_guard_unavailable", true)
                .await
                .is_ok()
        );
        assert!(final_claim.payload(&store).await.ok().unwrap().is_none());
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT status FROM prompt_audit_jobs WHERE id='example'"
            )
            .fetch_one(&store.0)
            .await
            .unwrap(),
            "failed"
        );
    }
}
