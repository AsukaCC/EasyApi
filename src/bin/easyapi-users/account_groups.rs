use super::{archive::open_copy, receipt_table::ReceiptTable, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::{collections::BTreeMap, path::Path};

const GROUPS: ReceiptTable = ReceiptTable {
    name: "account_groups",
    frame: "account-group-edge",
    schema_error: "unexpected account group schema",
    columns: &[
        ("account_id", "account_id", "uuid", false),
        ("group_id", "group_id", "uuid", false),
        ("priority", "priority", "int4", false),
        ("created_at", "created_us", "timestamptz", false),
    ],
};

#[derive(Serialize, Deserialize, sqlx::FromRow)]
struct SourceEdge {
    account_id: String,
    group_id: String,
    priority: i32,
    created_us: i64,
    group_deleted: bool,
    account_deleted: bool,
    parent_id: Option<String>,
}

impl Stage {
    pub(super) async fn collect_account_groups(
        &mut self,
        pg: &mut PgConnection,
        totals: &mut BTreeMap<String, i64>,
    ) -> Result<()> {
        GROUPS.check_required_columns(pg).await?;
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.account_groups")
            .fetch_one(&mut *pg)
            .await?;
        self.write_frame("account-group-count", &count.to_be_bytes())?;
        let mut rows = sqlx::query_as::<_, SourceEdge>(
            "SELECT m.account_id::text,m.group_id::text,m.priority,
                    (extract(epoch FROM m.created_at)*1000000)::bigint AS created_us,
                    g.deleted_at IS NOT NULL AS group_deleted, a.deleted_at IS NOT NULL AS account_deleted,
                    a.parent_account_id::text AS parent_id
             FROM public.account_groups m JOIN public.groups g ON g.id=m.group_id
             JOIN public.accounts a ON a.id=m.account_id ORDER BY m.account_id,m.group_id"
        ).fetch(pg);
        let (mut seen, mut deleted_accounts, mut children, mut deleted_groups) = (0, 0, 0, 0);
        while let Some(edge) = rows
            .try_next()
            .await
            .context("cannot read source account membership")?
        {
            self.write_frame(
                &format!("account-group-edge:{seen}"),
                &serde_json::to_vec(&edge)?,
            )?;
            seen += 1;
            deleted_accounts += i64::from(edge.account_deleted);
            children += i64::from(!edge.account_deleted && edge.parent_id.is_some());
            deleted_groups += i64::from(edge.group_deleted);
        }
        ensure!(
            seen == count,
            "missing source account or group for membership"
        );
        for (name, n) in [
            ("account_group_memberships", seen),
            (
                "account_group_memberships_on_live_parents",
                seen - children - deleted_accounts,
            ),
            ("account_group_memberships_on_live_children", children),
            (
                "account_group_memberships_on_deleted_accounts",
                deleted_accounts,
            ),
            (
                "account_group_memberships_on_deleted_groups",
                deleted_groups,
            ),
        ] {
            totals.insert(name.into(), n);
        }
        Ok(())
    }

    pub(super) async fn install_account_groups(&mut self, path: &Path) -> Result<()> {
        let count = i64::from_be_bytes(
            self.read_frame("account-group-count")?
                .as_slice()
                .try_into()?,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for i in 0..count {
            let edge: SourceEdge =
                serde_json::from_slice(&self.read_frame(&format!("account-group-edge:{i}"))?)?;
            // Require the staged owner and group to describe the same source
            // entities, including soft deletions and the parent of a shadow.
            let saved: Option<(String,String,i32,i64,bool)> = sqlx::query_as(
                "INSERT INTO legacy_account_group_memberships(account_id,group_id,priority,created_us,source_group_deleted)
                 SELECT k.account_id,g.id,?3,?4,?5 FROM legacy_account_kinds k JOIN groups g ON g.id=?2
                 WHERE k.account_id=?1 AND (g.deleted_at IS NOT NULL)=?5
                 AND k.parent_account_id IS ?6 AND EXISTS(
                     SELECT 1 FROM legacy_account_deletions d WHERE d.account_id=k.account_id)=?7
                 RETURNING account_id,group_id,priority,created_us,source_group_deleted"
            ).bind(&edge.account_id).bind(&edge.group_id).bind(edge.priority).bind(edge.created_us)
                .bind(edge.group_deleted).bind(&edge.parent_id).bind(edge.account_deleted)
                .fetch_optional(&mut *tx).await.context("cannot install account group membership")?;
            ensure!(
                saved
                    == Some((
                        edge.account_id,
                        edge.group_id,
                        edge.priority,
                        edge.created_us,
                        edge.group_deleted
                    )),
                "account group destination mismatch"
            );
        }
        let manifest = sqlx::query(
            "INSERT INTO legacy_account_group_manifest(singleton,source_id,memberships)
            SELECT 1,?,? WHERE (SELECT count(*) FROM legacy_account_group_memberships)=?",
        )
        .bind(&self.source)
        .bind(count)
        .bind(count)
        .execute(&mut *tx)
        .await?;
        ensure!(
            manifest.rows_affected() == 1,
            "account group destination count mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
