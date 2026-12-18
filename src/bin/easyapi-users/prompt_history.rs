//! Read the fixed PostgreSQL job/event projection in the same snapshot as the users.
use super::{archive::open_copy, prompt_cache::Cache, stage::Stage};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, SecondsFormat};
use easyapi::Store;
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::Value;
use sqlx::{Connection, FromRow, PgConnection, SqliteConnection};
use std::{collections::BTreeMap, path::Path};
use zeroize::Zeroizing;

const SNAPSHOT: &str = "jsonb_strip_nulls(jsonb_build_object(
    'request_id', request_id, 'user_id', coalesce(user_id::text,''), 'username', username_snapshot,
    'user_email', user_email_snapshot, 'api_key_id', coalesce(api_key_id::text,''),
    'api_key_name', api_key_name_snapshot, 'group_id', group_id::text, 'group_name', group_name,
    'provider', provider, 'endpoint', endpoint, 'protocol', protocol, 'model', model,
    'prompt_hash',prompt_hash, 'redacted_preview',redacted_preview, 'full_prompt','', 'stage',stage))";

#[derive(Clone, Copy)]
enum Rows {
    Jobs,
    Events,
}
impl Rows {
    fn table(self) -> &'static str {
        match self {
            Self::Jobs => "prompt_audit_jobs",
            Self::Events => "prompt_audit_events",
        }
    }
    fn select(self) -> String {
        let fields = match self {
            Self::Jobs => format!("id::text,execution_mode mode,status,config_version,max_attempts,attempts,
                claim_version,next_attempt_at,processing_started_at,processed_at,last_error_code,
                last_error_message,created_at,updated_at,({SNAPSHOT} || jsonb_build_object(
                'prompt_length',prompt_length,'message_count',message_count)) snapshot"),
            Self::Events => format!("id::text, job_id::text,created_at,decision,risk_level,action,categories,
                matched_scanners,scanner_scores,scanner_evidence,scanner_backend,scanner_version,guard_endpoint_id,
                policy_id,policy_version,config_version,chunk_total,latency_ms,full_prompt,({SNAPSHOT} ||
                jsonb_build_object('prompt_length',0,'message_count',0)) snapshot"),
        };
        format!(
            "SELECT row_to_json(r)::text FROM (SELECT {fields} FROM public.{} ORDER BY id) r",
            self.table()
        )
    }
}
fn utc(raw: &str) -> Result<String> {
    Ok(DateTime::parse_from_rfc3339(raw)
        .context("invalid source audit timestamp")?
        .to_utc()
        .to_rfc3339_opts(SecondsFormat::Nanos, true))
}
// The runtime schedules at second precision. Keep the exact original times in
// the origin record and never run a migrated retry or expire a lease early.
fn schedule_second(raw: &str) -> Result<i64> {
    let at = DateTime::parse_from_rfc3339(raw)?;
    Ok(at.timestamp() + i64::from(at.timestamp_subsec_nanos() != 0))
}

#[derive(Deserialize, FromRow, PartialEq)]
struct Job {
    id: String,
    mode: String,
    status: String,
    config_version: i64,
    max_attempts: i64,
    attempts: i64,
    claim_version: i64,
    next_attempt_at: String,
    processing_started_at: Option<String>,
    processed_at: Option<String>,
    last_error_code: String,
    last_error_message: String,
    created_at: String,
    updated_at: String,
    snapshot: String,
}
impl Job {
    async fn install(&self, db: &mut SqliteConnection) -> Result<()> {
        let next = schedule_second(&self.next_attempt_at)?;
        let lease = self
            .processing_started_at
            .as_deref()
            .map(schedule_second)
            .transpose()?;
        sqlx::query("INSERT INTO prompt_audit_jobs(id,mode,status,config_version,max_attempts,attempts,
            claim_version,next_attempt_at,lease_at,last_error_code,created_at,snapshot) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&self.id).bind(&self.mode).bind(&self.status).bind(self.config_version).bind(self.max_attempts)
            .bind(self.attempts).bind(self.claim_version).bind(next).bind(lease).bind(&self.last_error_code)
            .bind(&self.created_at).bind(&self.snapshot).execute(&mut *db).await?;
        sqlx::query("INSERT INTO prompt_audit_job_origins(job_id,next_attempt,processing_started,processed,updated,last_error_message)
            VALUES(?,?,?,?,?,?)").bind(&self.id).bind(&self.next_attempt_at).bind(&self.processing_started_at)
            .bind(&self.processed_at).bind(&self.updated_at).bind(&self.last_error_message).execute(&mut *db).await?;
        let row:Job = sqlx::query_as("SELECT j.id,mode,status,config_version,max_attempts,attempts,claim_version,
            o.next_attempt next_attempt_at,o.processing_started processing_started_at,o.processed processed_at,
            last_error_code,last_error_message,created_at,o.updated updated_at,snapshot FROM prompt_audit_jobs j
            JOIN prompt_audit_job_origins o ON o.job_id=j.id WHERE j.id=? AND j.next_attempt_at=? AND j.lease_at IS ?")
            .bind(&self.id).bind(next).bind(lease).fetch_one(db).await?;
        ensure!(row == *self, "historical audit job readback differs");
        Ok(())
    }
}
impl Stage {
    pub(super) async fn collect_prompt_history(
        &mut self,
        pg: &mut PgConnection,
        totals: &mut BTreeMap<String, i64>,
        mut cache: Option<&mut Cache>,
    ) -> Result<()> {
        self.collect_moderation_hashes(cache.as_deref_mut()).await?;
        for kind in [Rows::Jobs, Rows::Events] {
            let table = kind.table();
            let count: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM public.{table}"))
                .fetch_one(&mut *pg)
                .await?;
            self.write_frame(table, &count.to_be_bytes())?;
            let select = kind.select();
            let mut rows = sqlx::query_scalar::<_, String>(&select).fetch(&mut *pg);
            let mut read = 0;
            while let Some(raw) = rows.try_next().await? {
                let raw = Zeroizing::new(raw);
                self.write_document(&format!("{table}:{read}"), raw.as_bytes())?;
                if matches!(kind, Rows::Jobs) {
                    #[derive(Deserialize)]
                    struct State<'a> {
                        id: &'a str,
                        status: &'a str,
                    }
                    let job: State = serde_json::from_str(&raw)
                        .ok()
                        .context("invalid historical audit job")?;
                    if !matches!(job.status, "done" | "failed") {
                        let cache=cache.as_deref_mut().context("in-flight audit jobs require the matching Redis snapshot (EASYAPI_LEGACY_REDIS_URL_FILE)")?;
                        let payload = cache.payload(job.id).await?;
                        self.write_frame(
                            &format!("audit-expiry:{}", job.id),
                            &payload.as_ref().map_or(-1, |p| p.0).to_be_bytes(),
                        )?;
                        if let Some((_, bytes)) = payload {
                            self.write_document(&format!("audit-body:{}", job.id), &bytes)?;
                        }
                    }
                }
                read += 1;
            }
            ensure!(read == count, "source audit history count differs");
            totals.insert(table.into(), count);
        }
        Ok(())
    }

    pub(super) async fn install_prompt_history(
        &mut self,
        path: &Path,
        store: &Store,
    ) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let hashes = self.install_moderation_hashes(&mut tx).await?;
        let (mut present, mut missing, mut expired) = (0u64, 0u64, 0u64);
        for kind in [Rows::Jobs, Rows::Events] {
            let table = kind.table();
            let count = i64::from_be_bytes(self.read_frame(table)?.as_slice().try_into()?);
            for n in 0..count {
                let raw = self.read_document(&format!("{table}:{n}"))?;
                let mut doc: Value = serde_json::from_slice(&raw)
                    .ok()
                    .context("invalid stored audit history")?;
                doc["created_at"] = utc(doc["created_at"]
                    .as_str()
                    .context("missing audit creation time")?)?
                .into();
                match kind {
                    Rows::Jobs => {
                        doc["snapshot"] = serde_json::to_string(&doc["snapshot"])?.into();
                        let mut job: Job = serde_json::from_value(doc)
                            .ok()
                            .context("invalid audit job")?;
                        job.last_error_message =
                            easyapi::moderation_excerpt(&job.last_error_message);
                        job.install(&mut tx).await?;
                        if !matches!(job.status.as_str(), "done" | "failed") {
                            let expiry = i64::from_be_bytes(
                                self.read_frame(&format!("audit-expiry:{}", job.id))?
                                    .as_slice()
                                    .try_into()?,
                            );
                            if expiry >= 0 {
                                let bytes =
                                    self.read_document(&format!("audit-body:{}", job.id))?;
                                let scan = std::str::from_utf8(&bytes)
                                    .ok()
                                    .context("invalid audit queue body")?;
                                if !store
                                    .import_prompt_payload(&mut tx, &job.id, scan, expiry)
                                    .await?
                                {
                                    expired += 1;
                                }
                                present += 1;
                            } else {
                                missing += 1;
                            }
                        }
                    }
                    Rows::Events => {
                        let Some(Value::String(full)) = doc
                            .as_object_mut()
                            .and_then(|obj| obj.remove("full_prompt"))
                        else {
                            anyhow::bail!("missing historical audit event body");
                        };
                        store
                            .import_prompt_event(&mut tx, doc, &Zeroizing::new(full))
                            .await?;
                    }
                }
            }
            let actual: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
                .fetch_one(&mut *tx)
                .await?;
            ensure!(actual == count, "candidate audit history count differs");
        }
        tx.commit().await?;
        self.prompt_cache_audit = Some(super::prompt_cache::CacheAudit {
            redis_supplied: hashes.is_some(),
            flagged_hashes: hashes,
            queued_bodies_in_snapshot: present,
            queued_bodies_missing_at_source: missing,
            bodies_expired_before_install: expired,
        });
        Ok(())
    }
}
