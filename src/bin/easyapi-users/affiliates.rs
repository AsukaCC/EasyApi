use super::receipt_table::ReceiptTable;
use super::{archive::open_copy, stage::Stage};
use anyhow::{Result, ensure};
use sqlx::Connection;
use std::path::Path;

impl Stage {
    pub(super) async fn record_affiliate_rebate_import(&self, path: &Path) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let [rate, days, cap] = easyapi::Store::AFFILIATE_POLICY_SETTINGS;
        // Called only after settings, profiles and ledger rows have passed source readback.
        sqlx::query("INSERT INTO affiliate_rebate_import(singleton,source_id,policy_rows,profiles,ledger_rows)
            SELECT singleton,source_id,(SELECT count(*) FROM affiliate_reward_settings WHERE name IN (?,?,?)),
            (SELECT count(*) FROM user_affiliates),(SELECT count(*) FROM user_affiliate_ledger)
            FROM certified_payment_config WHERE source_id=?")
            .bind(rate).bind(days).bind(cap).bind(&self.source).execute(&mut *tx).await?;
        let verified: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM certified_affiliate_rebate_import WHERE source_id=?)",
        )
        .bind(&self.source)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(verified, "affiliate rebate migration source mismatch");
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}

pub(super) const BACKFILLS: ReceiptTable = ReceiptTable {
    name: "affiliate_reward_backfill_runs",
    frame: "affiliate-backfill",
    schema_error: "unexpected affiliate reward backfill schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("status", "status", "varchar", false),
        ("preview_token", "preview_token", "varchar", false),
        ("inviter_points", "inviter_points", "numeric", false),
        (
            "inviter_validity_days",
            "inviter_validity_days",
            "int4",
            false,
        ),
        ("invitee_points", "invitee_points", "numeric", false),
        (
            "invitee_validity_days",
            "invitee_validity_days",
            "int4",
            false,
        ),
        ("eligible_relations", "eligible_relations", "int4", false),
        ("processed_relations", "processed_relations", "int4", false),
        ("inviter_grants", "inviter_grants", "int4", false),
        ("invitee_grants", "invitee_grants", "int4", false),
        (
            "inviter_points_granted",
            "inviter_points_granted",
            "numeric",
            false,
        ),
        (
            "invitee_points_granted",
            "invitee_points_granted",
            "numeric",
            false,
        ),
        ("error_message", "error_message", "text", false),
        ("created_by", "created_by", "uuid", true),
        ("created_at", "created_us", "timestamptz", false),
        ("started_at", "started_us", "timestamptz", true),
        ("completed_at", "completed_us", "timestamptz", true),
        ("updated_at", "updated_us", "timestamptz", false),
    ],
};

pub(super) const LEDGER: ReceiptTable = ReceiptTable {
    name: "user_affiliate_ledger",
    frame: "affiliate-ledger",
    schema_error: "unexpected affiliate ledger schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("user_id", "user_id", "uuid", false),
        ("action", "action", "varchar", false),
        ("amount", "amount", "numeric", false),
        ("source_user_id", "source_user_id", "uuid", true),
        ("source_order_id", "source_order_id", "uuid", true),
        ("frozen_until", "frozen_until_us", "timestamptz", true),
        ("balance_after", "balance_after", "numeric", true),
        ("aff_quota_after", "aff_quota_after", "numeric", true),
        (
            "aff_frozen_quota_after",
            "aff_frozen_quota_after",
            "numeric",
            true,
        ),
        (
            "aff_history_quota_after",
            "aff_history_quota_after",
            "numeric",
            true,
        ),
        (
            "reserved_reversal_amount",
            "reserved_reversal_amount",
            "numeric",
            false,
        ),
        ("reversed_amount", "reversed_amount", "numeric", false),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
    ],
};

pub(super) const PROFILES: ReceiptTable = ReceiptTable {
    name: "user_affiliates",
    frame: "user-affiliate",
    schema_error: "unexpected affiliate profile schema",
    columns: &[
        ("user_id", "user_id", "uuid", false),
        ("aff_code", "aff_code", "varchar", false),
        ("inviter_id", "inviter_id", "uuid", true),
        ("aff_count", "aff_count", "int4", false),
        ("aff_quota", "aff_quota", "numeric", false),
        ("aff_frozen_quota", "aff_frozen_quota", "numeric", false),
        ("aff_history_quota", "aff_history_quota", "numeric", false),
        (
            "aff_rebate_rate_percent",
            "aff_rebate_rate_percent",
            "numeric",
            true,
        ),
        ("aff_code_custom", "aff_code_custom", "bool", false),
        (
            "aff_code_regeneration_period_start",
            "regeneration_period_us",
            "timestamptz",
            true,
        ),
        (
            "aff_code_regeneration_count",
            "aff_code_regeneration_count",
            "int4",
            false,
        ),
        ("inviter_bound_at", "inviter_bound_us", "timestamptz", true),
        (
            "binding_reward_version",
            "binding_reward_version",
            "int2",
            false,
        ),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
    ],
};
