//! Import existing grant receipts, never send a historical row through the grant workflow.
use super::{archive::open_copy, receipt_table::ReceiptTable, stage::Stage};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sqlx::{Connection, PgConnection};
use std::path::Path;

// PG name, destination name, PG udt, nullable. Cast JSONB to text to keep SQL NULL distinct.
const COLUMNS: &[(&str, &str, &str, bool)] = &[
    ("id", "id", "uuid", false),
    ("user_id", "user_id", "uuid", false),
    ("group_id", "group_id", "uuid", false),
    ("platform", "platform", "varchar", false),
    ("validity_days", "validity_days", "int4", false),
    ("source_type", "source_type", "varchar", false),
    ("source_id", "source_id", "varchar", false),
    ("blocked_by_subscription_id", "blocked_by", "uuid", true),
    (
        "expected_activation_at",
        "expected_activation_us",
        "timestamptz",
        true,
    ),
    ("status", "status", "varchar", false),
    (
        "activated_subscription_id",
        "activated_subscription_id",
        "uuid",
        true,
    ),
    ("activation_mode", "activation_mode", "varchar", false),
    (
        "forfeited_subscription_ids",
        "forfeited_subscription_ids",
        "jsonb",
        true,
    ),
    ("activated_at", "activated_at_us", "timestamptz", true),
    ("cancelled_at", "cancelled_at_us", "timestamptz", true),
    ("last_error", "last_error", "text", false),
    ("assigned_by", "assigned_by", "uuid", true),
    ("notes", "notes", "text", false),
    ("created_at", "created_at_us", "timestamptz", false),
    ("updated_at", "updated_at_us", "timestamptz", false),
    ("reset_card_count", "reset_card_count", "int4", false),
    (
        "reset_card_validity_days",
        "reset_card_validity_days",
        "int4",
        false,
    ),
];

const TABLE: ReceiptTable = ReceiptTable {
    name: "pending_subscriptions",
    frame: "pending-sub",
    schema_error: "unsupported pending subscription schema",
    columns: COLUMNS,
};

#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub(super) struct Audit {
    records: i64,
    pending: i64,
    activated: i64,
    cancelled: i64,
    reset_card_count: i64,
}

const COUNTS: &str = "SELECT count(*) records,count(*) FILTER(WHERE status='PENDING') pending,
    count(*) FILTER(WHERE status='ACTIVATED') activated,count(*) FILTER(WHERE status='CANCELLED') cancelled,
    coalesce(sum(reset_card_count),0) reset_card_count FROM ";

// Historical links can point at tombstones; group/platform names and current status can change.
// IDs in user_subscriptions were projected from PG UUIDs. Membership tests check both ID and owner.
const INVALID: &str = "SELECT EXISTS(SELECT 1 FROM pending_subscriptions p WHERE reset_card_count<0 OR reset_card_validity_days<=0
    OR (blocked_by IS NOT NULL AND NOT EXISTS(SELECT 1 FROM user_subscriptions s WHERE s.id=p.blocked_by AND s.user_id=p.user_id))
    OR (activated_subscription_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM user_subscriptions s WHERE s.id=p.activated_subscription_id AND s.user_id=p.user_id AND s.group_id=p.group_id))
    OR (forfeited_subscription_ids IS NOT NULL AND (json_type(forfeited_subscription_ids)<>'array' OR EXISTS(
        SELECT 1 FROM json_each(p.forfeited_subscription_ids) f WHERE f.type<>'text' OR NOT EXISTS(
            SELECT 1 FROM user_subscriptions s WHERE s.id=lower(f.value) AND s.user_id=p.user_id)))))";

impl Stage {
    pub(super) async fn collect_pending_subscriptions(
        &mut self,
        pg: &mut PgConnection,
    ) -> Result<()> {
        TABLE.check(pg).await?;
        let expected: Audit = sqlx::query_as(&format!("{COUNTS}public.pending_subscriptions"))
            .fetch_one(&mut *pg)
            .await?;
        TABLE.collect(pg, self, expected.records).await?;
        self.pending_subscriptions = Some(expected);
        Ok(())
    }

    pub(super) async fn install_pending_subscriptions(&mut self, path: &Path) -> Result<Audit> {
        let audit = self
            .pending_subscriptions
            .take()
            .context("missing pending subscription snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let certified:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_usage_manifest JOIN legacy_email_identity_manifest USING(singleton,source_id) JOIN legacy_user_creation_defaults USING(singleton,source_id) WHERE source_id=?)").bind(&self.source).fetch_one(&mut *tx).await?;
        ensure!(certified, "pending subscription snapshot source mismatch");
        TABLE.install(&mut tx, self, audit.records).await?;
        ensure!(
            !sqlx::query_scalar::<_, bool>(INVALID)
                .fetch_one(&mut *tx)
                .await?,
            "invalid pending subscription linkage or snapshot"
        );
        let saved: Audit = sqlx::query_as(&format!("{COUNTS}pending_subscriptions"))
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            saved == audit,
            "pending subscription reconciliation mismatch"
        );
        sqlx::query("INSERT INTO legacy_pending_manifest(singleton,source_id,records,pending,activated,cancelled,reset_card_count) VALUES(1,?,?,?,?,?,?)").bind(&self.source).bind(audit.records).bind(audit.pending).bind(audit.activated).bind(audit.cancelled).bind(audit.reset_card_count).execute(&mut *tx).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(audit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Seek;

    #[tokio::test]
    async fn only_a_complete_same_source_batch_can_certify_the_queue() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("queue.sqlite");
        let mut db = crate::archive::empty_copy(&path).await?;
        let source = uuid::Uuid::now_v7();
        sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user')").execute(&mut db).await?;
        sqlx::query("INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,?,0,'0','0','0')").bind(source.to_string()).execute(&mut db).await?;
        sqlx::query("INSERT INTO legacy_user_creation_defaults VALUES(1,?,'pg','0','[]')")
            .bind(source.to_string())
            .execute(&mut db)
            .await?;
        sqlx::query("INSERT INTO legacy_email_identity_manifest VALUES(1,'different',0,0)")
            .execute(&mut db)
            .await?;
        // Try a provenance mismatch, duplicate source, wrong count and finally a clean retry.
        for (i, (second_source, expected_cards)) in [("b", 4), ("a", 4), ("b", 5), ("b", 4)]
            .into_iter()
            .enumerate()
        {
            if i == 1 {
                sqlx::query("UPDATE legacy_email_identity_manifest SET source_id=?")
                    .bind(source.to_string())
                    .execute(&mut db)
                    .await?;
            }
            let mut stage = Stage::open(&path, source, false, crate::Mode::RehearseKeys)?;
            stage.pending_subscriptions = Some(Audit {
                records: 2,
                pending: 0,
                activated: 0,
                cancelled: 2,
                reset_card_count: expected_cards,
            });
            for (n, src) in ["a", second_source].into_iter().enumerate() {
                let row = json!([
                    format!("row-{n}"),
                    "u",
                    "00000000-0000-7000-8000-000000000001",
                    "anthropic",
                    7,
                    "fixture",
                    src,
                    null,
                    null,
                    "CANCELLED",
                    null,
                    "",
                    null,
                    null,
                    132,
                    "",
                    null,
                    "",
                    100,
                    132,
                    2,
                    30
                ]);
                stage.write_frame(&format!("pending-sub:{n}"), &serde_json::to_vec(&row)?)?;
            }
            stage.spool.rewind()?;
            assert_eq!(
                stage.install_pending_subscriptions(&path).await.is_ok(),
                i == 3
            );
            let totals:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM pending_subscriptions),(SELECT count(*) FROM legacy_pending_manifest),(SELECT count(*) FROM user_subscriptions),(SELECT count(*) FROM default_subscription_jobs)").fetch_one(&mut db).await?;
            assert_eq!(totals, if i == 3 { (2, 1, 0, 0) } else { (0, 0, 0, 0) });
        }
        Ok(())
    }
}
