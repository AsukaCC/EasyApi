use super::{Error, Result};
use sqlx::SqliteConnection;

pub(super) async fn apply(db: &mut SqliteConnection, id: &str) -> Result<()> {
    let role: String =
        sqlx::query_scalar("SELECT role FROM users WHERE id=? AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(Error::NotFound)?;
    if role == "admin" {
        return Err(Error::Protected(
            "ADMIN_DELETE_FORBIDDEN",
            "cannot delete admin user; change the role to user first",
        ));
    }

    // Stock is opening stock minus local cancellation events. Fold the release
    // into the opening before removing those events to keep live stock constant.
    for statement in [
        "WITH releases AS (
            SELECT c.released_plan_id plan_id,count(*) n FROM order_cancellations c
            JOIN payment_history_records p ON p.kind='order' AND p.id=c.order_id
            WHERE p.parent=? AND c.released_plan_id IS NOT NULL GROUP BY c.released_plan_id)
         UPDATE legacy_plan_stock SET stock_frozen=stock_frozen-releases.n
         FROM releases WHERE id=releases.plan_id",
        "DELETE FROM order_wallet_releases WHERE user_id=?",
        "DELETE FROM order_cancellations WHERE order_id IN (SELECT id FROM payment_history_records WHERE kind='order' AND parent=?)",
        "DELETE FROM payment_order_archives WHERE order_id IN (SELECT id FROM payment_history_records WHERE kind='order' AND parent=?)",
        "DELETE FROM legacy_order_inventory WHERE id IN (SELECT id FROM payment_history_records WHERE kind='order' AND parent=?)",
        "DELETE FROM payment_history_records WHERE kind='audit' AND parent IN (SELECT id FROM payment_history_records WHERE kind='order' AND parent=?)",
        "UPDATE user_affiliate_ledger SET source_order_id=NULL WHERE source_order_id IN (SELECT id FROM payment_history_records WHERE kind='order' AND parent=?)",
        "DELETE FROM payment_history_records WHERE kind='order' AND parent=?",
        "DELETE FROM legacy_payment_refunds WHERE user_id=?",
        "DELETE FROM legacy_hold_allocations WHERE hold_id IN (SELECT id FROM legacy_wallet_holds WHERE user_id=?)",
        "DELETE FROM legacy_wallet_holds WHERE user_id=?",
        "DELETE FROM legacy_hold_openings WHERE user_id=?",
        "DELETE FROM legacy_hold_grant_differences WHERE grant_id IN (SELECT id FROM wallet_bonus_grants WHERE user_id=?)",
        "DELETE FROM wallet_bonus_grants WHERE user_id=?",
        "DELETE FROM legacy_grant_openings WHERE user_id=?",
        "DELETE FROM default_subscription_jobs WHERE user_id=?",
        "DELETE FROM user_creation_audit WHERE user_id=?",
        "DELETE FROM admin_balance_adjustments WHERE user_id=?",
        "DELETE FROM admin_wallet_receipts WHERE json_extract(response,'$.id')=?",
        "DELETE FROM admin_wallet_events WHERE user_id=?",
        "DELETE FROM legacy_point_details WHERE id IN (SELECT id FROM legacy_wallet_history WHERE user_id=?)",
        "DELETE FROM legacy_wallet_idempotency WHERE transaction_id IN (SELECT id FROM legacy_wallet_history WHERE user_id=?)",
        "DELETE FROM legacy_wallet_history WHERE user_id=?",
        "DELETE FROM wallet_usage_debits WHERE user_id=?",
        "DELETE FROM dashboard_day_users WHERE user_id=?",
        "DELETE FROM dashboard_hour_users WHERE user_id=?",
        "DELETE FROM message_calls WHERE user_id=?",
        "DELETE FROM legacy_usage_history WHERE user_id=?",
        "DELETE FROM ops_imported_errors WHERE id IN (SELECT id FROM user_error_events WHERE user_id=?1
            UNION ALL SELECT id FROM ops_archived_error_details WHERE user_id=?1
            UNION ALL SELECT id FROM monitor_imported_errors WHERE user_id=?1)",
        "DELETE FROM monitor_imported_errors WHERE user_id=?",
        "DELETE FROM user_error_events WHERE user_id=?",
        "DELETE FROM ops_system_logs WHERE user_id=?",
        "DELETE FROM ops_ingress_reject_aggregates WHERE user_id=?",
        "DELETE FROM usage_cleanup_tasks WHERE created_by=?",
        "UPDATE usage_cleanup_tasks SET canceled_by=NULL WHERE canceled_by=?",
        "DELETE FROM usage_cost_events WHERE user_id=?",
        "DELETE FROM key_create_receipts WHERE user_id=?",
        "DELETE FROM key_create_limits WHERE user_id=?",
        "DELETE FROM personal_keys WHERE user_id=?",
        "DELETE FROM user_dynamic_rate_usage WHERE user_id=?",
        "DELETE FROM user_allowed_groups WHERE user_id=?",
        "DELETE FROM user_level_assignments WHERE user_id=?",
        "DELETE FROM subscription_admin_events WHERE subscription_id IN (SELECT id FROM user_subscriptions WHERE user_id=?)",
        "DELETE FROM pending_subscriptions WHERE user_id=?",
        "DELETE FROM user_subscriptions WHERE user_id=?",
        "UPDATE pending_subscriptions SET assigned_by=NULL WHERE assigned_by=?",
        "UPDATE user_subscriptions SET assigned_by=NULL WHERE assigned_by=?",
        "DELETE FROM account_import_receipts WHERE admin_id=?",
        "DELETE FROM user_restore_audit WHERE user_id=?",
        "DELETE FROM user_admin_edit_events WHERE user_id=?",
        "DELETE FROM users WHERE id=?",
    ] {
        sqlx::query(statement).bind(id).execute(&mut *db).await?;
    }
    Ok(())
}
