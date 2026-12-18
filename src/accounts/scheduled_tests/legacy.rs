use crate::{
    accounts::{Error, Result, crypto},
    auth::keys::Keys,
};
use sqlx::SqliteConnection;
use uuid::Uuid;

fn context(plan: &str, id: &str) -> String {
    format!("scheduled-test-result/{plan}/{id}")
}

pub(super) fn output(keys: &Keys, plan: &str, id: &str, blob: &[u8]) -> Result<[String; 2]> {
    crypto::open_json(keys, &context(plan, id), blob)
}

#[cfg(feature = "legacy-postgres")]
impl crate::Store {
    pub fn seal_legacy_test_output(
        &self,
        plan: Uuid,
        id: Uuid,
        text: &str,
        error: &str,
    ) -> anyhow::Result<Vec<u8>> {
        let ctx = context(&plan.to_string(), &id.to_string());
        let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&[text, error])?);
        crypto::seal_bytes(&self.1, &ctx, &bytes)
            .map_err(|_| anyhow::anyhow!("cannot protect legacy scheduled test output"))
    }
    pub fn verify_legacy_test_output(
        &self,
        plan: Uuid,
        id: Uuid,
        blob: &[u8],
        text: &str,
        error: &str,
    ) -> anyhow::Result<()> {
        let saved = output(&self.1, &plan.to_string(), &id.to_string(), blob)
            .map_err(|_| anyhow::anyhow!("cannot verify legacy scheduled test output"))?;
        anyhow::ensure!(
            saved[0] == text && saved[1] == error,
            "legacy scheduled test output differs"
        );
        Ok(())
    }
}

// Invoked only in the transaction which creates the explicit account mapping.
// Clearing the pending rows commits atomically with both the mapping and the ZIP receipt.
pub(in crate::accounts) async fn bind(
    db: &mut SqliteConnection,
    source: Uuid,
    old: Uuid,
    new: &str,
) -> Result<()> {
    let manifest: Option<String> = sqlx::query_scalar(
        "SELECT source_id FROM legacy_scheduled_test_manifest WHERE singleton=1",
    )
    .fetch_optional(&mut *db)
    .await?;
    let Some(source_id) = manifest else {
        return Ok(());
    };
    if source_id != source.to_string() {
        return Err(Error::ProxyFailure(
            axum::http::StatusCode::CONFLICT,
            "MIGRATION_SOURCE_MISMATCH",
            "Scheduled test snapshot does not match migration source",
        ));
    }
    let old = old.to_string();
    let collision:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pending_scheduled_test_plans p JOIN scheduled_test_plans s ON s.id=p.id WHERE p.account_id=?1)
        OR EXISTS(SELECT 1 FROM pending_scheduled_test_plans p JOIN pending_scheduled_test_results r ON r.plan_id=p.id JOIN scheduled_test_results s ON s.id=r.id WHERE p.account_id=?1)")
        .bind(&old).fetch_one(&mut *db).await?;
    if collision {
        return Err(Error::ProxyFailure(
            axum::http::StatusCode::CONFLICT,
            "MIGRATION_SCHEDULED_TEST_CONFLICT",
            "Scheduled test ID already in use",
        ));
    }
    sqlx::query("INSERT INTO scheduled_test_plans(id,account_id,model_id,cron_expression,enabled,auto_recover,max_results,last_run_at,next_run_at,created_at,updated_at)
                 SELECT id,?,model_id,cron_expression,enabled,auto_recover,max_results,last_run_at,next_run_at,created_at,updated_at
                 FROM pending_scheduled_test_plans WHERE account_id=?")
        .bind(new).bind(&old).execute(&mut *db).await?;
    sqlx::query("INSERT INTO scheduled_test_results(id,plan_id,status,legacy_output,latency_ms,started_at,finished_at,created_at)
                 SELECT r.id,r.plan_id,r.status,r.legacy_output,r.latency_ms,r.started_at,r.finished_at,r.created_at
                 FROM pending_scheduled_test_results r JOIN pending_scheduled_test_plans p ON p.id=r.plan_id WHERE p.account_id=?")
        .bind(&old).execute(&mut *db).await?;
    sqlx::query("DELETE FROM pending_scheduled_test_plans WHERE account_id=?")
        .bind(old)
        .execute(db)
        .await?;
    Ok(())
}
