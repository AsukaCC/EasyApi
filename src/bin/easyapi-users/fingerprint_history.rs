//! Preserve source IDs until the matching account is explicitly imported.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Result, anyhow, ensure};
use easyapi::Store;
use futures_util::TryStreamExt;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use uuid::Uuid;

#[derive(Deserialize)]
struct Run {
    id: Uuid,
    account_id: Uuid,
    started_us: i64,
    snapshot: Value,
}
#[derive(Deserialize)]
struct Schedule {
    account_id: Uuid,
    user_id: Uuid,
    enabled: bool,
    next_run_us: i64,
    options: Value,
}

#[derive(Clone, Copy)]
pub(super) enum Archive {
    Runs,
    Schedules,
}
impl Archive {
    pub(super) const ALL: [Self; 2] = [Self::Runs, Self::Schedules];
    pub(super) fn table(self) -> &'static str {
        match self {
            Self::Runs => "model_fingerprint_runs",
            Self::Schedules => "model_fingerprint_schedules",
        }
    }
    fn fields(self) -> &'static str {
        match self {
            Self::Runs => {
                "id,account_id,(extract(epoch FROM started_at)*1000000)::bigint started_us,snapshot"
            }
            Self::Schedules => {
                "account_id,user_id,enabled,(extract(epoch FROM next_run_at)*1000000)::bigint next_run_us,options"
            }
        }
    }
    pub(super) async fn collect(self, stage: &mut Stage, pg: &mut PgConnection) -> Result<i64> {
        let table = self.table();
        let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM public.{table}"))
            .fetch_one(&mut *pg)
            .await?;
        stage.write_frame(&format!("{table}-count"), &total.to_be_bytes())?;
        let fields = self.fields();
        let key = match self {
            Self::Runs => "id",
            Self::Schedules => "account_id",
        };
        let sql = format!(
            "SELECT row_to_json(r)::text FROM (SELECT {fields} FROM public.{table}) r ORDER BY {key}"
        );
        let mut rows = sqlx::query_scalar::<_, String>(&sql).fetch(pg);
        let mut count = 0;
        while let Some(doc) = rows.try_next().await? {
            let doc = zeroize::Zeroizing::new(doc);
            match self {
                Self::Runs => {
                    Store::validate_legacy_fingerprint(&decode::<Run>(doc.as_bytes())?.snapshot)?
                }
                Self::Schedules => Store::validate_fingerprint_schedule(
                    &decode::<Schedule>(doc.as_bytes())?.options,
                )?,
            }
            stage.write_document(&format!("{table}:{count}"), doc.as_bytes())?;
            count += 1;
        }
        ensure!(
            count == total,
            "model fingerprint source count differs in {table}"
        );
        Ok(total)
    }
    pub(super) async fn install(self, stage: &mut Stage, path: &Path, store: &Store) -> Result<()> {
        let table = self.table();
        let total = i64::from_be_bytes(
            stage
                .read_frame(&format!("{table}-count"))?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String = sqlx::query_scalar(
            "SELECT source_id FROM legacy_account_creation_manifest WHERE singleton=1",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            source == stage.source,
            "model fingerprint account source differs"
        );
        for i in 0..total {
            let doc = stage.read_document(&format!("{table}:{i}"))?;
            match self {
                Self::Runs => {
                    let r: Run = decode(&doc)?;
                    store
                        .import_legacy_fingerprint(
                            &mut tx,
                            r.id,
                            r.account_id,
                            r.started_us,
                            &r.snapshot,
                        )
                        .await?;
                }
                Self::Schedules => {
                    let s: Schedule = decode(&doc)?;
                    store
                        .import_fingerprint_schedule(
                            &mut tx,
                            s.account_id,
                            s.user_id,
                            s.enabled,
                            s.next_run_us,
                            &s.options,
                        )
                        .await?;
                }
            }
        }
        let count: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM {table} WHERE source_account_id IS NOT NULL"
        ))
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            count == total,
            "model fingerprint destination count differs in {table}"
        );
        tx.commit().await?;
        Ok(())
    }
}
fn decode<T: DeserializeOwned>(doc: &[u8]) -> Result<T> {
    serde_json::from_slice(doc).map_err(|_| anyhow!("invalid model fingerprint archive row"))
}
