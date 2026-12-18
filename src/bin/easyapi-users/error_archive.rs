//! User projection only. Unattributed ops rows never enter the encrypted staging stream.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

const ROWS: &str = "DECLARE user_errors NO SCROLL CURSOR FOR SELECT row_to_json(r)::text FROM (
 SELECT id::text, user_id::text, api_key_id::text, group_id::text,(extract(epoch FROM created_at)*1000000)::bigint us,
 coalesce(nullif(requested_model,''),model,'') model,coalesce(inbound_endpoint,'') endpoint,coalesce(platform,'') platform,
 error_phase phase,error_type kind,coalesce(status_code,0) status,upstream_status_code upstream,is_count_tokens counted,
 stream,request_type,host(client_ip) ip,CASE WHEN octet_length(error_body)<=8192 THEN error_body END body
 FROM public.ops_error_logs WHERE user_id IS NOT NULL) r";

#[derive(Serialize, Deserialize)]
struct Row {
    id: String,
    user_id: String,
    api_key_id: Option<String>,
    group_id: Option<String>,
    us: i64,
    model: String,
    endpoint: String,
    platform: String,
    phase: String,
    kind: String,
    status: i64,
    upstream: Option<i64>,
    counted: bool,
    stream: bool,
    request_type: Option<i64>,
    ip: Option<String>,
    body: Option<String>,
}

impl Row {
    fn redact(&mut self) {
        self.body = self
            .body
            .take()
            .map(Zeroizing::new)
            .and_then(|s| easyapi::public_provider_error_type(s.as_bytes()))
            .map(|t| serde_json::json!({"error":{"type":t}}).to_string());
        if !matches!(
            self.phase.as_str(),
            "request" | "auth" | "routing" | "upstream" | "network" | "account_auth" | "internal"
        ) {
            self.phase = "other".into();
        }
        if !matches!(
            self.kind.as_str(),
            "cyber_policy"
                | "rate_limit_error"
                | "billing_error"
                | "subscription_error"
                | "invalid_request_error"
        ) {
            self.kind = "other".into();
        }
        // Only the standardized incoming endpoint, never its query string or the upstream target.
        self.endpoint.truncate(
            self.endpoint
                .find(['?', '#'])
                .unwrap_or(self.endpoint.len()),
        );
        if !self.endpoint.starts_with('/') || self.endpoint.starts_with("//") {
            self.endpoint.clear();
        }
    }
    fn message(&self) -> &'static str {
        match (self.phase.as_str(), self.kind.as_str()) {
            ("upstream" | "network" | "account_auth", _) => "Upstream request failed",
            ("auth", _) => "Request not authorized",
            ("routing", _) => "Service unavailable for this request",
            ("request", "rate_limit_error") => "Rate limit exceeded",
            ("request", "billing_error" | "subscription_error") => "Insufficient balance or quota",
            ("request", "invalid_request_error") => "Invalid request",
            ("internal", _) => "Internal service error",
            _ => "Request failed",
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
struct Bucket {
    owner: String,
    rows: i64,
    listed: i64,
    counted: i64,
    first_us: i64,
    last_us: i64,
}

#[derive(Default, Serialize)]
pub(super) struct Audit {
    source_rows: i64,
    unowned: i64,
    owned: i64,
    listed: i64,
    count_tokens: i64,
    recovered: i64,
    owners: i64,
    first_us: Option<i64>,
    last_us: Option<i64>,
}

impl Stage {
    pub(super) async fn collect_errors(&mut self, pg: &mut PgConnection) -> Result<()> {
        let (source_rows, unowned) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE user_id IS NULL) FROM public.ops_error_logs",
        )
        .fetch_one(&mut *pg)
        .await
        .context("cannot inventory historical errors")?;
        let mut audit = Audit {
            source_rows,
            unowned,
            ..Default::default()
        };
        sqlx::query(ROWS)
            .execute(&mut *pg)
            .await
            .context("cannot open user error projection")?;
        loop {
            let batch: Vec<String> = sqlx::query_scalar("FETCH FORWARD 32 FROM user_errors")
                .fetch_all(&mut *pg)
                .await
                .context("cannot read user error projection")?;
            if batch.is_empty() {
                break;
            }
            for raw in batch {
                let mut row: Row = serde_json::from_str(&Zeroizing::new(raw))
                    .context("invalid historical error projection")?;
                row.redact();
                self.write_frame(
                    &format!("error:{}", audit.owned),
                    &Zeroizing::new(serde_json::to_vec(&row)?),
                )?;
                audit.owned += 1;
            }
        }
        sqlx::query("CLOSE user_errors").execute(&mut *pg).await?;
        ensure!(
            audit.owned == source_rows - unowned,
            "historical error snapshot count mismatch"
        );
        let mut groups=sqlx::query_as::<_,Bucket>("SELECT user_id::text owner,count(*) rows,count(*) FILTER (WHERE NOT is_count_tokens AND (coalesce(status_code,0)>=400 OR error_type='cyber_policy')) listed,count(*) FILTER (WHERE is_count_tokens) counted,(extract(epoch FROM min(created_at))*1000000)::bigint first_us,(extract(epoch FROM max(created_at))*1000000)::bigint last_us FROM public.ops_error_logs WHERE user_id IS NOT NULL GROUP BY user_id").fetch(&mut *pg);
        while let Some(g) = groups
            .try_next()
            .await
            .context("cannot reconcile source error owners")?
        {
            self.write_frame(
                &format!("error-owner:{}", audit.owners),
                &serde_json::to_vec(&g)?,
            )?;
            audit.owners += 1;
            audit.listed += g.listed;
            audit.count_tokens += g.counted;
            audit.recovered += g.rows - g.listed - g.counted;
            audit.first_us = Some(audit.first_us.map_or(g.first_us, |x| x.min(g.first_us)));
            audit.last_us = Some(audit.last_us.map_or(g.last_us, |x| x.max(g.last_us)));
        }
        self.error_history = Some(audit);
        Ok(())
    }

    pub(super) async fn install_errors(&mut self, path: &Path) -> Result<Audit> {
        let a = self
            .error_history
            .take()
            .context("missing historical error snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for n in 0..a.owned {
            let r: Row = serde_json::from_slice(&self.read_frame(&format!("error:{n}"))?)?;
            sqlx::query("INSERT INTO user_error_events(id,user_id,key_id,group_id,created_us,phase,kind,status_code,upstream_status_code,is_count_tokens,model,endpoint,platform,message,error_body,stream,request_type,client_ip) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
                .bind(&r.id).bind(&r.user_id).bind(&r.api_key_id).bind(&r.group_id).bind(r.us).bind(&r.phase).bind(&r.kind).bind(r.status).bind(r.upstream).bind(r.counted).bind(&r.model).bind(&r.endpoint).bind(&r.platform).bind(r.message()).bind(r.body.as_deref().unwrap_or("")).bind(r.stream).bind(r.request_type).bind(&r.ip).execute(&mut *tx).await.context("cannot install historical error: check direct owner and unique ID")?;
        }
        let wrong:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_error_events e JOIN personal_keys k ON k.id=e.key_id WHERE e.user_id<>k.user_id)").fetch_one(&mut *tx).await?;
        ensure!(!wrong, "historical error key owner mismatch");
        for n in 0..a.owners {
            let expected: Bucket =
                serde_json::from_slice(&self.read_frame(&format!("error-owner:{n}"))?)?;
            let actual=sqlx::query_as::<_,Bucket>("SELECT user_id owner,count(*) rows,sum(is_count_tokens=0 AND (status_code>=400 OR kind='cyber_policy')) listed,sum(is_count_tokens) counted,min(created_us) first_us,max(created_us) last_us FROM user_error_events WHERE user_id=? GROUP BY user_id").bind(&expected.owner).fetch_optional(&mut *tx).await?;
            ensure!(
                actual.as_ref() == Some(&expected),
                "historical error owner, visibility or time bounds mismatch"
            );
        }
        let installed: i64 = sqlx::query_scalar("SELECT count(*) FROM user_error_events")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            installed == a.owned,
            "installed historical error count mismatch"
        );
        sqlx::query("INSERT INTO legacy_error_manifest(singleton,source_id,source_rows,unowned,owned,listed,count_tokens,recovered,owners,first_us,last_us) VALUES(1,?,?,?,?,?,?,?,?,?,?)")
            .bind(&self.source).bind(a.source_rows).bind(a.unowned).bind(a.owned).bind(a.listed).bind(a.count_tokens).bind(a.recovered).bind(a.owners).bind(a.first_us).bind(a.last_us)
            .execute(&mut *tx).await.context("cannot certify historical error inventory")?;
        tx.commit().await?;
        db.close().await?;
        Ok(a)
    }
}
