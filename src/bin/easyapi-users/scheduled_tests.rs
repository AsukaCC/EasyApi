//! Move test history with its original plan identity, independently of the account ZIP.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Result, anyhow, ensure};
use chrono::{DateTime, Utc};
use easyapi::Store;
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection, SqliteConnection};
use std::path::Path;
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize, PartialEq)]
struct Plan {
    id: Uuid,
    account_id: Uuid,
    model_id: String,
    cron_expression: String,
    enabled: bool,
    auto_recover: bool,
    max_results: i64,
    last_run_at: Option<DateTime<Utc>>,
    next_run_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, PartialEq)]
struct History {
    id: Uuid,
    plan_id: Uuid,
    status: String,
    latency_ms: i64,
    started_at: DateTime<Utc>,
    finished_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
}
#[derive(Deserialize)]
struct ResultRow {
    #[serde(flatten)]
    history: History,
    response_text: String,
    error_message: String,
}

impl Stage {
    pub(super) async fn collect_scheduled_tests(
        &mut self,
        pg: &mut PgConnection,
    ) -> Result<(i64, i64, i64)> {
        let (plans, results, deleted_plans):(i64,i64,i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM public.scheduled_test_plans),
                    (SELECT count(*) FROM public.scheduled_test_results),
                    (SELECT count(*) FROM public.scheduled_test_plans p JOIN public.accounts a ON a.id=p.account_id WHERE a.deleted_at IS NOT NULL)"
        ).fetch_one(&mut *pg).await?;
        self.write_frame(
            "scheduled-test-counts",
            &serde_json::to_vec(&[plans, results])?,
        )?;
        for (label, query, expected) in [
            (
                "scheduled-test-plan",
                "SELECT row_to_json(p)::text FROM (SELECT id,account_id,model_id,cron_expression,enabled,auto_recover,max_results,last_run_at,next_run_at,created_at,updated_at FROM public.scheduled_test_plans) p ORDER BY id",
                plans,
            ),
            (
                "scheduled-test-result",
                "SELECT row_to_json(r)::text FROM (SELECT id,plan_id,status,response_text,error_message,latency_ms,started_at,finished_at,created_at FROM public.scheduled_test_results) r ORDER BY id",
                results,
            ),
        ] {
            let mut rows = sqlx::query_scalar::<_, String>(query).fetch(&mut *pg);
            let mut count = 0;
            while let Some(doc) = rows.try_next().await? {
                let doc = Zeroizing::new(doc);
                self.write_document(&format!("{label}:{count}"), doc.as_bytes())?;
                count += 1;
            }
            ensure!(count == expected, "source scheduled test count differs");
        }
        Ok((plans, results, deleted_plans))
    }
    pub(super) async fn install_scheduled_tests(
        &mut self,
        path: &Path,
        store: &Store,
    ) -> Result<()> {
        let [plans, results]: [i64; 2] =
            serde_json::from_slice(&self.read_frame("scheduled-test-counts")?)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for i in 0..plans {
            let doc = self.read_document(&format!("scheduled-test-plan:{i}"))?;
            let plan: Plan = serde_json::from_slice(&doc)
                .map_err(|_| anyhow!("invalid legacy scheduled test plan"))?;
            install_plan(&mut tx, &plan).await?;
        }
        for i in 0..results {
            let doc = self.read_document(&format!("scheduled-test-result:{i}"))?;
            let result: ResultRow = serde_json::from_slice(&doc)
                .map_err(|_| anyhow!("invalid legacy scheduled test result"))?;
            install_result(&mut tx, store, result).await?;
        }
        let n = sqlx::query(
            "INSERT INTO legacy_scheduled_test_manifest(singleton,source_id,plans,results)
            SELECT 1,source_id,?,? FROM legacy_account_creation_manifest WHERE source_id=?
            AND (SELECT count(*) FROM pending_scheduled_test_plans)=?
            AND (SELECT count(*) FROM pending_scheduled_test_results)=?",
        )
        .bind(plans)
        .bind(results)
        .bind(&self.source)
        .bind(plans)
        .bind(results)
        .execute(&mut *tx)
        .await?;
        ensure!(
            n.rows_affected() == 1,
            "scheduled test destination counts or account source differ"
        );
        tx.commit().await?;
        Ok(())
    }
}

async fn install_plan(db: &mut SqliteConnection, p: &Plan) -> Result<()> {
    // Serializing chrono timestamps converts PG offsets to UTC while retaining microseconds.
    let saved:String=sqlx::query_scalar("INSERT INTO pending_scheduled_test_plans(id,account_id,model_id,cron_expression,enabled,auto_recover,max_results,last_run_at,next_run_at,created_at,updated_at)
        VALUES(?1->>'id',?1->>'account_id',?1->>'model_id',?1->>'cron_expression',?1->>'enabled',?1->>'auto_recover',
               ?1->>'max_results',?1->>'last_run_at',?1->>'next_run_at',?1->>'created_at',?1->>'updated_at')
        RETURNING json_object('id',id,'account_id',account_id,'model_id',model_id,'cron_expression',cron_expression,
            'enabled',json(iif(enabled,'true','false')),'auto_recover',json(iif(auto_recover,'true','false')),
            'max_results',max_results,'last_run_at',last_run_at,'next_run_at',next_run_at,'created_at',created_at,'updated_at',updated_at)")
        .bind(serde_json::to_string(p)?).fetch_one(db).await?;
    ensure!(
        serde_json::from_str::<Plan>(&saved)? == *p,
        "scheduled test plan readback differs"
    );
    Ok(())
}

async fn install_result(db: &mut SqliteConnection, store: &Store, row: ResultRow) -> Result<()> {
    let h = row.history;
    let output =
        store.seal_legacy_test_output(h.plan_id, h.id, &row.response_text, &row.error_message)?;
    let (saved,blob):(String,Vec<u8>)=sqlx::query_as("INSERT INTO pending_scheduled_test_results(id,plan_id,status,latency_ms,started_at,finished_at,created_at,legacy_output)
        VALUES(?1->>'id',?1->>'plan_id',?1->>'status',?1->>'latency_ms',?1->>'started_at',?1->>'finished_at',?1->>'created_at',?2)
        RETURNING json_object('id',id,'plan_id',plan_id,'status',status,'latency_ms',latency_ms,'started_at',started_at,'finished_at',finished_at,'created_at',created_at),legacy_output")
        .bind(serde_json::to_string(&h)?).bind(output).fetch_one(db).await?;
    ensure!(
        serde_json::from_str::<History>(&saved)? == h,
        "scheduled test metadata readback differs"
    );
    store.verify_legacy_test_output(
        h.plan_id,
        h.id,
        &blob,
        &row.response_text,
        &row.error_message,
    )
}
