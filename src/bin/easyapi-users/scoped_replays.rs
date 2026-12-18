use super::{
    archive::open_copy,
    extend_receipt,
    reset_replays::{Audit, digest},
    stage::Stage,
};
use anyhow::{Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Record {
    scope: String,
    key: String,
    fingerprint: String,
    expires: i64,
    response: Option<Value>,
}

impl Stage {
    pub(super) async fn collect_scoped_replays(&mut self, pg: &mut PgConnection) -> Result<()> {
        let mut namespaces = Vec::new();
        let mut keys = sqlx::query_as::<_, (String, String)>(
            "SELECT id,policy::text FROM public.scoped_admin_api_keys",
        )
        .fetch(&mut *pg);
        while let Some((id, policy)) = keys.try_next().await? {
            namespaces.push(easyapi::legacy_extend_namespace(&id, &policy)?);
        }
        drop(keys);
        let expected:i64 = sqlx::query_scalar("SELECT count(*) FROM public.idempotency_records WHERE scope LIKE 'scoped-admin:%' AND expires_at>transaction_timestamp()").fetch_one(&mut *pg).await?;
        self.write_frame("scoped-replay-count", &expected.to_be_bytes())?;
        let mut rows = sqlx::query_as::<_,(String,String,String,i64,Option<String>)>(
            "SELECT scope,idempotency_key_hash,request_fingerprint,(extract(epoch FROM expires_at)*1000000)::bigint,
             CASE WHEN scope=ANY($1) AND status='succeeded' AND response_status=200 AND octet_length(response_body)<=65536 THEN response_body END
             FROM public.idempotency_records WHERE scope LIKE 'scoped-admin:%' AND expires_at>transaction_timestamp()
             ORDER BY scope,idempotency_key_hash").bind(&namespaces).fetch(&mut *pg);
        let mut count = 0i64;
        while let Some((scope, key, fingerprint, expires, body)) = rows.try_next().await? {
            ensure!(
                scope.strip_prefix("scoped-admin:").is_some_and(digest)
                    && digest(&key)
                    && digest(&fingerprint),
                "invalid scoped confirmation digest"
            );
            let response = body
                .and_then(|s| serde_json::from_str(&s).ok())
                .and_then(|v| extend_receipt::parse(&v));
            let record = Record {
                scope,
                key,
                fingerprint,
                expires,
                response,
            };
            self.write_frame(
                &format!("scoped-replay:{count}"),
                &serde_json::to_vec(&record)?,
            )?;
            count += 1;
        }
        drop(rows);
        ensure!(
            count == expected,
            "scoped confirmation source count mismatch"
        );
        Ok(())
    }

    pub(super) async fn install_scoped_replays(&mut self, path: &Path) -> Result<Audit> {
        let records = i64::from_be_bytes(
            self.read_frame("scoped-replay-count")?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let mut replayable = 0;
        for n in 0..records {
            let r: Record =
                serde_json::from_slice(&self.read_frame(&format!("scoped-replay:{n}"))?)?;
            let response = match r.response {
                Some(v) => easyapi::checked_extend_receipt(&mut tx, v).await?,
                None => None,
            };
            replayable += i64::from(response.is_some());
            sqlx::query("INSERT INTO legacy_scoped_admin_receipts(scope,key_hash,fingerprint,expires_us,extend_response) VALUES(?,?,?,?,?)")
                .bind(r.scope).bind(r.key).bind(r.fingerprint).bind(r.expires).bind(response.map(|v|v.to_string())).execute(&mut *tx).await?;
        }
        let actual: (i64, i64) = sqlx::query_as(
            "SELECT count(*),count(extend_response) FROM legacy_scoped_admin_receipts",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            actual == (records, replayable),
            "scoped confirmation candidate count mismatch"
        );
        let updated=sqlx::query("UPDATE legacy_admin_extend_manifest SET scoped_records=?,scoped_replayable=? WHERE singleton=1 AND source_id=? AND scoped_records IS NULL")
            .bind(records).bind(replayable).bind(&self.source).execute(&mut *tx).await?;
        ensure!(
            updated.rows_affected() == 1,
            "scoped confirmation source mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(Audit {
            records,
            replayable,
        })
    }
}
