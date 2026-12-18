use super::{
    config::{self, Config, DraftEndpoint, Endpoint, Update},
    repo,
};
use crate::{Store, settings::security_import::credential};
use anyhow::{Context, Result, ensure};
use ring::aead::LessSafeKey;
use serde::Deserialize;
use serde_json::Value;
use sqlx::SqliteConnection;
use zeroize::Zeroizing;

#[derive(Deserialize, Default)]
#[serde(default)]
struct SourceNode {
    #[serde(flatten)]
    fields: Endpoint,
    token_ciphertext: String,
}

fn storage_config(store: &Store, raw: &str, old: Option<&LessSafeKey>) -> Result<Config> {
    let doc: Value = serde_json::from_str(raw)
        .ok()
        .context("invalid prompt audit storage JSON")?;
    ensure!(
        doc.is_object() || doc.is_null(),
        "invalid prompt audit storage settings"
    );
    let defaults = Config::default();
    let mut policy = serde_json::to_value(&defaults.policy)?;
    for (name, value) in policy.as_object_mut().expect("policy object") {
        if let Some(saved) = doc.get(name).filter(|v| !v.is_null()) {
            *value = saved.clone();
        }
    }
    let mut policy: config::Policy = serde_json::from_value(policy)
        .ok()
        .context("invalid prompt audit policy fields")?;
    if policy.strategy.trim().is_empty() {
        policy.strategy = "priority".into()
    }
    if policy.worker_count == 0 {
        policy.worker_count = defaults.policy.worker_count
    }
    if policy.queue_capacity == 0 {
        policy.queue_capacity = defaults.policy.queue_capacity
    }
    if policy.scanners.is_empty() {
        policy.scanners = defaults.policy.scanners.clone()
    } else {
        policy
            .scanners
            .retain(|s| config::SCANNERS.contains(&config::category(s).as_str()));
        ensure!(
            !policy.scanners.is_empty(),
            "no recognized prompt audit scanner"
        );
    }
    policy.group_ids.retain(|s| !s.trim().is_empty());
    let mut endpoints = Vec::new();
    let mut tokens = Vec::new();
    if let Some(list) = doc.get("endpoints").filter(|v| !v.is_null()) {
        for value in list.as_array().context("invalid prompt audit endpoints")? {
            let mut fields = value
                .as_object()
                .context("invalid prompt audit endpoint")?
                .clone();
            fields.retain(|_, v| !v.is_null());
            let node: SourceNode = serde_json::from_value(Value::Object(fields))
                .ok()
                .context("invalid prompt audit endpoint fields")?;
            let mut ep = node.fields;
            if ep.timeout_ms == 0 {
                ep.timeout_ms = 3000
            }
            if ep.input_limit == 0 {
                ep.input_limit = 4000
            }
            endpoints.push(DraftEndpoint {
                fields: ep,
                ..Default::default()
            });
            tokens.push(node.token_ciphertext);
        }
    }
    let mut imported = Config::default()
        .next(
            store,
            Update {
                policy,
                endpoints,
                expected_config_version: 1,
            },
            String::new(),
        )
        .ok()
        .context("invalid stored prompt audit policy or endpoint")?;
    for (ep, encoded) in imported.endpoints.iter_mut().zip(tokens) {
        if !encoded.is_empty() {
            let plain = credential(old, &encoded)?;
            ep.set_imported_token(store, &plain)?;
        }
    }
    let text = |key: &str, default: &str| -> Result<String> {
        match doc.get(key).filter(|v| !v.is_null()) {
            Some(v) => Ok(v
                .as_str()
                .context("invalid prompt audit metadata")?
                .to_owned()),
            None => Ok(default.to_owned()),
        }
    };
    imported.updated_by = text("updated_by", "")?;
    imported.change_summary = text("change_summary", "")?;
    imported.updated_at = text("updated_at", &defaults.updated_at)?;
    chrono::DateTime::parse_from_rfc3339(&imported.updated_at)
        .ok()
        .context("invalid prompt audit update time")?;
    imported.config_version = match doc.get("config_version").filter(|v| !v.is_null()) {
        Some(v) => v.as_i64().context("invalid prompt audit version")?.max(1),
        None => 1,
    };
    Ok(imported)
}
fn compare(store: &Store, left: &Config, right: &Config) -> Result<()> {
    ensure!(
        left.public(store, false) == right.public(store, false),
        "candidate prompt audit configuration differs"
    );
    for (a, b) in left.endpoints.iter().zip(&right.endpoints) {
        let open = |ep: &config::SavedEndpoint| -> Result<Zeroizing<String>> {
            ep.token(store)
                .ok()
                .context("cannot verify candidate prompt audit token")
        };
        ensure!(
            *open(a)? == *open(b)?,
            "candidate prompt audit token differs"
        );
    }
    Ok(())
}
pub(in crate::settings) async fn import_config(
    store: &Store,
    db: &mut SqliteConnection,
    raw: &str,
    old: Option<&LessSafeKey>,
) -> Result<(usize, usize, i64)> {
    let cfg = storage_config(store, raw, old)?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM prompt_audit_config WHERE singleton=1)")
            .fetch_one(&mut *db)
            .await?;
    if !exists {
        repo::save(db, &cfg)
            .await
            .ok()
            .context("cannot write candidate prompt audit settings")?;
    }
    let saved = repo::load(db)
        .await
        .ok()
        .context("cannot read candidate prompt audit settings")?;
    compare(store, &cfg, &saved)?;
    let tokens = saved
        .endpoints
        .iter()
        .filter(|ep| ep.has_saved_token())
        .count();
    Ok((saved.endpoints.len(), tokens, saved.config_version))
}

impl Store {
    pub async fn import_prompt_event(
        &self,
        db: &mut SqliteConnection,
        mut event: Value,
        full: &str,
    ) -> Result<()> {
        use super::events;
        events::append_summaries(&mut event);
        let field = |name: &str| event[name].as_str().context("missing source event field");
        let id = field("id")?;
        let job = field("job_id")?;
        let created = field("created_at")?;
        ensure!(
            event["snapshot"]["full_prompt"] == "",
            "invalid audit event list projection"
        );
        let sealed = crate::settings::smtp::seal_setting(self, events::aad(id).as_bytes(), full)
            .ok()
            .context("cannot seal historical event body")?;
        let indexed: (String, String) = sqlx::query_as(
            "INSERT INTO prompt_audit_events(id,job_id,created_at,metadata,full_prompt)
            VALUES(?,?,?,?,?) RETURNING job_id,created_at",
        )
        .bind(id)
        .bind(job)
        .bind(created)
        .bind(event.to_string())
        .bind(sealed)
        .fetch_one(&mut *db)
        .await?;
        ensure!(
            indexed.0 == job && indexed.1 == created,
            "historical event index differs"
        );
        let mut detail = events::get(self, db, id)
            .await
            .ok()
            .flatten()
            .context("cannot read back historical event")?;
        let body = detail["snapshot"]["full_prompt"].take();
        ensure!(body.as_str() == Some(full), "historical audit body differs");
        detail["snapshot"]["full_prompt"] = "".into();
        ensure!(detail == event, "historical event metadata differs");
        Ok(())
    }

    pub async fn import_prompt_payload(
        &self,
        db: &mut SqliteConnection,
        job: &str,
        text: &str,
        expiry: i64,
    ) -> Result<bool> {
        use crate::settings::smtp;
        let aad = super::queue::aad(job);
        let sealed = smtp::seal_setting(self, aad.as_bytes(), text)
            .ok()
            .context("cannot seal historical temporary body")?;
        let expires_at = expiry / 1000 + i64::from(expiry % 1000 != 0);
        let row: Option<(Vec<u8>, i64, i64)> = sqlx::query_as(
            "INSERT INTO prompt_audit_payloads(job_id,ciphertext,expires_at,source_expiry_ms)
            SELECT ?1,?2,?3,?4 WHERE ?4>CAST(unixepoch('subsec')*1000 AS INTEGER) RETURNING ciphertext,expires_at,source_expiry_ms",
        )
        .bind(job)
        .bind(sealed)
        .bind(expires_at)
        .bind(expiry)
        .fetch_optional(db)
        .await?;
        let Some(row) = row else { return Ok(false) };
        let opened = smtp::open_setting(self, aad.as_bytes(), &row.0)
            .ok()
            .context("cannot verify historical temporary body")?;
        ensure!(
            opened.as_slice() == text.as_bytes() && row.2 == expiry && row.1 == expires_at,
            "historical temporary body differs"
        );
        Ok(true)
    }
}

#[cfg(test)]
mod history_contract {
    use super::*;
    use serde_json::json;
    #[tokio::test]
    async fn upgrade_keeps_sequence_after_deletion_and_allows_sibling_events() -> Result<()> {
        use sqlx::Connection;
        for keep_first in [false, true] {
            let mut db = SqliteConnection::connect("sqlite::memory:").await?;
            for schema in [
                include_str!("../../../migrations/0313_prompt_audit_events.sql"),
                include_str!("../../../migrations/0314_prompt_audit_queue.sql"),
            ] {
                sqlx::raw_sql(schema).execute(&mut db).await?;
            }
            for id in ["first", "last"] {
                sqlx::query("INSERT INTO prompt_audit_jobs(id,mode,status,config_version,max_attempts,snapshot,created_at)
                    VALUES(?,'blocking','done',1,1,'{}','2026-01-01')").bind(id).execute(&mut db).await?;
                sqlx::query(
                    "INSERT INTO prompt_audit_events(id,job_id,metadata,full_prompt,created_at)
                    VALUES(?,?,'{}',X'0102','2026-01-01')",
                )
                .bind(id)
                .bind(id)
                .execute(&mut db)
                .await?;
            }
            sqlx::query("DELETE FROM prompt_audit_events WHERE id='last' OR ?=0")
                .bind(keep_first)
                .execute(&mut db)
                .await?;
            sqlx::raw_sql(include_str!(
                "../../../migrations/0315_prompt_audit_history.sql"
            ))
            .execute(&mut db)
            .await?;
            let old: Vec<(i64, String, Vec<u8>)> =
                sqlx::query_as("SELECT sequence,id,full_prompt FROM prompt_audit_events")
                    .fetch_all(&mut db)
                    .await?;
            if keep_first {
                assert_eq!(old, vec![(1, "first".to_owned(), vec![1, 2])]);
            } else {
                assert!(old.is_empty());
            }
            let serial: i64 = sqlx::query_scalar(
                "INSERT INTO prompt_audit_events(id,job_id,metadata,full_prompt,created_at)
                VALUES('next','first','{}',X'0304','2026-01-02') RETURNING sequence",
            )
            .fetch_one(&mut db)
            .await?;
            assert_eq!(serial, 3);
        }
        Ok(())
    }

    #[tokio::test]
    async fn siblings_keep_the_job_and_only_detail_opens_the_body() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("audit.sqlite")).await?;
        let mut db = store.0.acquire().await?;
        let job = uuid::Uuid::now_v7().to_string();
        let created = "2026-01-01T00:00:00.000000000Z";
        sqlx::query("INSERT INTO prompt_audit_jobs(id,mode,status,config_version,max_attempts,snapshot,created_at)
            VALUES(?,'blocking','done',1,1,'{}',?)").bind(&job).bind(created).execute(&mut *db).await?;
        let ids = [
            uuid::Uuid::now_v7().to_string(),
            uuid::Uuid::now_v7().to_string(),
        ];
        for id in &ids {
            let event = json!({"id":id,"job_id":job,"created_at":created,"snapshot":{"full_prompt":"","prompt_hash":"fixture"},
                "decision":"flag","risk_level":"high","action":"Warn","categories":[],"matched_scanners":["pii"],
                "scanner_scores":{"pii":0.8},"scanner_evidence":{"pii":"synthetic evidence"}});
            store
                .import_prompt_event(&mut db, event, "synthetic archival body")
                .await?;
        }
        let (metadata, sealed): (String, Vec<u8>) =
            sqlx::query_as("SELECT metadata,full_prompt FROM prompt_audit_events WHERE id=?")
                .bind(&ids[0])
                .fetch_one(&mut *db)
                .await?;
        assert!(
            !metadata.contains("synthetic archival body")
                && !sealed.windows(8).any(|s| s == b"archival")
        );
        let fields: Value = serde_json::from_str(&metadata)?;
        assert_eq!(
            fields["issue_summaries"][0]["evidence"],
            "synthetic evidence"
        );
        assert_eq!(fields["issue_summaries"][0]["severity_label"], "高");
        assert!(
            !store
                .import_prompt_payload(&mut db, &job, "expired", 1501)
                .await?
        );
        let future =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp() * 1000
                + 60_501;
        assert!(
            store
                .import_prompt_payload(&mut db, &job, "synthetic\0region", future)
                .await?
        );
        let expiry: (i64, i64) = sqlx::query_as(
            "SELECT expires_at,source_expiry_ms FROM prompt_audit_payloads WHERE job_id=?",
        )
        .bind(&job)
        .fetch_one(&mut *db)
        .await?;
        assert_eq!(expiry, (future / 1000 + 1, future));
        let delete = super::super::events::remove(&mut db, &ids[..1])
            .await
            .ok()
            .context("delete first event")?;
        assert_eq!((delete.deleted_events, delete.deleted_jobs), (1, 0));
        let delete = super::super::events::remove(&mut db, &ids[1..])
            .await
            .ok()
            .context("delete remaining event")?;
        assert_eq!((delete.deleted_events, delete.deleted_jobs), (1, 1));
        Ok(())
    }
}
