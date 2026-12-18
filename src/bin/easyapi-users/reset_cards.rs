use super::{archive::open_copy, receipt_table::ReceiptTable, stage::Stage};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sqlx::{Connection, PgConnection};
use std::path::Path;

const TABLE: ReceiptTable = ReceiptTable {
    name: "subscription_reset_cards",
    frame: "reset-card",
    schema_error: "unsupported reset card schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("subscription_id", "subscription_id", "uuid", false),
        ("user_id", "user_id", "uuid", false),
        ("group_id", "group_id", "uuid", false),
        ("status", "status", "varchar", false),
        ("issued_at", "issued_us", "timestamptz", false),
        ("expires_at", "expires_us", "timestamptz", false),
        ("consumed_at", "consumed_us", "timestamptz", true),
        ("issued_by", "issued_by", "uuid", true),
        ("consumed_by", "consumed_by", "uuid", true),
        ("source_type", "source_type", "varchar", false),
        ("source_id", "source_id", "varchar", false),
        ("grant_batch_id", "grant_batch_id", "uuid", false),
        ("grant_index", "grant_index", "int4", false),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
    ],
};
#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub(super) struct Audit {
    records: i64,
    available: i64,
    consumed: i64,
    expired: i64,
    revoked: i64,
    batches: i64,
}
const COUNTS: &str = "SELECT count(*) records,count(*) FILTER(WHERE status='available') available,count(*) FILTER(WHERE status='consumed') consumed,count(*) FILTER(WHERE status='expired') expired,count(*) FILTER(WHERE status='revoked') revoked,count(DISTINCT grant_batch_id) batches FROM ";
impl Stage {
    pub(super) async fn collect_cards(&mut self, pg: &mut PgConnection) -> Result<()> {
        TABLE.check(pg).await?;
        let audit: Audit = sqlx::query_as(&format!("{COUNTS}public.subscription_reset_cards"))
            .fetch_one(&mut *pg)
            .await?;
        TABLE.collect(pg, self, audit.records).await?;
        self.reset_cards = Some(audit);
        Ok(())
    }
    pub(super) async fn install_cards(&mut self, path: &Path) -> Result<Audit> {
        let audit = self
            .reset_cards
            .take()
            .context("missing reset card snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let same:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_pending_manifest JOIN legacy_usage_manifest USING(singleton,source_id) JOIN legacy_email_identity_manifest USING(singleton,source_id) WHERE source_id=?)").bind(&self.source).fetch_one(&mut *tx).await?;
        ensure!(same, "reset card snapshot source mismatch");
        TABLE.install(&mut tx, self, audit.records).await?;
        let bad:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscription_reset_cards c WHERE NOT EXISTS(SELECT 1 FROM user_subscriptions s WHERE s.id=c.subscription_id AND s.user_id=c.user_id AND s.group_id=c.group_id)) OR EXISTS(SELECT 1 FROM subscription_reset_cards GROUP BY grant_batch_id HAVING min(subscription_id)<>max(subscription_id) OR min(source_type)<>max(source_type) OR min(source_id)<>max(source_id))").fetch_one(&mut *tx).await?;
        ensure!(!bad, "invalid reset card ownership or batch");
        let actual: Audit = sqlx::query_as(&format!("{COUNTS}subscription_reset_cards"))
            .fetch_one(&mut *tx)
            .await?;
        ensure!(actual == audit, "reset card reconciliation mismatch");
        sqlx::query("INSERT INTO legacy_reset_card_manifest(singleton,source_id,records,available,consumed,expired,revoked,batches) VALUES(1,?,?,?,?,?,?,?)").bind(&self.source).bind(audit.records).bind(audit.available).bind(audit.consumed).bind(audit.expired).bind(audit.revoked).bind(audit.batches).execute(&mut *tx).await?;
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
    async fn conflicting_second_card_rolls_back_the_first_and_its_manifest() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("cards.sqlite");
        let mut db = crate::archive::empty_copy(&path).await?;
        let source = uuid::Uuid::now_v7();
        sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('owner','owner@example.test','unused','user'); INSERT INTO groups(id,name) VALUES('g','plan'); INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us) VALUES('s','owner','g',1,9);").execute(&mut db).await?;
        for statement in [
            "INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,?,0,'0','0','0')",
            "INSERT INTO legacy_email_identity_manifest VALUES(1,?,0,0)",
            "INSERT INTO legacy_pending_manifest VALUES(1,?,0,0,0,0,0)",
        ] {
            sqlx::query(statement)
                .bind(source.to_string())
                .execute(&mut db)
                .await?;
        }
        for second_index in [1, 4] {
            let mut stage = Stage::open(&path, source, false, crate::Mode::RehearseKeys)?;
            stage.reset_cards = Some(Audit {
                records: 2,
                available: 2,
                consumed: 0,
                expired: 0,
                revoked: 0,
                batches: 1,
            });
            for (i, index) in [1, second_index].into_iter().enumerate() {
                let row = json!([
                    format!("card-{i}"),
                    "s",
                    "owner",
                    "g",
                    "available",
                    1,
                    9,
                    null,
                    null,
                    null,
                    "manual",
                    "fixture",
                    "batch",
                    index,
                    1,
                    1
                ]);
                stage.write_frame(&format!("reset-card:{i}"), &serde_json::to_vec(&row)?)?;
            }
            stage.spool.rewind()?;
            assert_eq!(stage.install_cards(&path).await.is_ok(), second_index == 4);
            let totals:(i64,i64)=sqlx::query_as("SELECT count(*),(SELECT count(*) FROM legacy_reset_card_manifest) FROM subscription_reset_cards").fetch_one(&mut db).await?;
            assert_eq!(totals, if second_index == 4 { (2, 1) } else { (0, 0) });
        }
        Ok(())
    }
}
