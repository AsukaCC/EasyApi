use super::{archive::open_copy, reset_replays::digest, stage::Stage};
use anyhow::{Result, ensure};
use easyapi::Store;
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

#[derive(sqlx::FromRow, Serialize, Deserialize)]
pub(super) struct Confirmation {
    pub(super) scope: String,
    pub(super) key_hash: String,
    pub(super) fingerprint: String,
    pub(super) status: String,
    pub(super) locked_us: Option<i64>,
    pub(super) expires_us: i64,
    pub(super) response: Option<String>,
}

impl Stage {
    pub(super) async fn collect_cleanup_replays(&mut self, pg: &mut PgConnection) -> Result<i64> {
        self.collect_keyed_replays(
            pg,
            "cleanup-replay",
            Store::LEGACY_CLEANUP_SCOPE,
            Store::legacy_cleanup_namespace,
        )
        .await
    }

    pub(super) async fn collect_keyed_replays(
        &mut self,
        pg: &mut PgConnection,
        prefix: &str,
        scope: &str,
        namespace: impl Fn(&str, &str) -> Result<String>,
    ) -> Result<i64> {
        self.collect_keyed_replays_with(pg, prefix, scope, namespace, |body| body)
            .await
    }

    pub(super) async fn collect_keyed_replays_with(
        &mut self,
        pg: &mut PgConnection,
        prefix: &str,
        scope: &str,
        namespace: impl Fn(&str, &str) -> Result<String>,
        project_response: impl Fn(Option<String>) -> Option<String>,
    ) -> Result<i64> {
        let mut scopes = vec![scope.to_owned()];
        let mut keys = sqlx::query_as::<_, (String, String)>(
            "SELECT id, policy::text FROM public.scoped_admin_api_keys",
        )
        .fetch(&mut *pg);
        while let Some((id, policy)) = keys.try_next().await? {
            scopes.push(namespace(&id, &policy)?);
        }
        drop(keys);
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.idempotency_records
            WHERE scope=ANY($1) AND expires_at>transaction_timestamp()",
        )
        .bind(&scopes)
        .fetch_one(&mut *pg)
        .await?;
        self.write_frame(&format!("{prefix}-count"), &count.to_be_bytes())?;
        let mut rows = sqlx::query_as::<_,Confirmation>("SELECT scope,idempotency_key_hash AS key_hash,
            request_fingerprint AS fingerprint,status,(extract(epoch FROM locked_until)*1000000)::bigint AS locked_us,
            (extract(epoch FROM expires_at)*1000000)::bigint AS expires_us,
            CASE WHEN status='succeeded' AND response_status=200
                 THEN coalesce(response_body,'') END AS response FROM public.idempotency_records
            WHERE scope=ANY($1) AND expires_at>transaction_timestamp() ORDER BY scope,idempotency_key_hash")
            .bind(&scopes).fetch(pg);
        let mut seen = 0;
        while let Some(mut r) = rows.try_next().await? {
            r.response = project_response(r.response);
            ensure!(
                digest(&r.key_hash)
                    && digest(&r.fingerprint)
                    && matches!(
                        r.status.as_str(),
                        "processing" | "succeeded" | "failed_retryable"
                    ),
                "invalid source operation receipt"
            );
            self.write_document(
                &format!("{prefix}:{seen}"),
                &Zeroizing::new(serde_json::to_vec(&r)?),
            )?;
            seen += 1;
        }
        ensure!(seen == count, "source operation receipt count mismatch");
        Ok(count)
    }

    pub(super) async fn install_cleanup_replays(
        &mut self,
        path: &Path,
        store: &Store,
    ) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("cleanup-replay-count")?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let claimed: Option<i64> = sqlx::query_scalar(
            "UPDATE legacy_usage_cleanup_manifest SET replay_records=?
            WHERE singleton=1 AND source_id=? AND replay_records IS NULL RETURNING replay_records",
        )
        .bind(count)
        .bind(&self.source)
        .fetch_optional(&mut *tx)
        .await?;
        ensure!(claimed == Some(count), "cleanup receipt source mismatch");
        for n in 0..count {
            let r: Confirmation =
                serde_json::from_slice(&self.read_document(&format!("cleanup-replay:{n}"))?)
                    .map_err(|_| anyhow::anyhow!("invalid staged cleanup receipt"))?;
            let blob = match r.response {
                Some(body) => store.protect_cleanup_confirmation(
                    &r.scope,
                    &r.key_hash,
                    &r.fingerprint,
                    if body.trim().is_empty() { "{}" } else { &body },
                )?,
                None => None,
            };
            sqlx::query("INSERT INTO legacy_cleanup_replays(scope,key_hash,fingerprint,status,locked_us,expires_us,envelope)
                         VALUES(?,?,?,?,?,?,?)")
                .bind(&r.scope).bind(&r.key_hash).bind(&r.fingerprint).bind(&r.status).bind(r.locked_us)
                .bind(r.expires_us).bind(&blob).execute(&mut *tx).await?;
            let verified: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM legacy_cleanup_replays
                WHERE scope=? AND key_hash=? AND fingerprint=? AND status=? AND locked_us IS ?
                AND expires_us=? AND envelope IS ?)",
            )
            .bind(&r.scope)
            .bind(&r.key_hash)
            .bind(&r.fingerprint)
            .bind(&r.status)
            .bind(r.locked_us)
            .bind(r.expires_us)
            .bind(&blob)
            .fetch_one(&mut *tx)
            .await?;
            ensure!(verified, "cleanup receipt reconciliation failed");
        }
        let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM legacy_cleanup_replays")
            .fetch_one(&mut *tx)
            .await?;
        ensure!(saved == count, "candidate cleanup receipt count mismatch");
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
