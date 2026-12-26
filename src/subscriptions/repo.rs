use super::*;

// Imported order fulfillment requires proof that both historical datasets are complete.
pub(super) async fn require_payment_records(db: &mut SqliteConnection) -> Result<()> {
    let records = sqlx::query_as::<_, (bool, bool)>(
        "SELECT pending_known, cards_known FROM subscription_read_policy",
    )
    .fetch_optional(db)
    .await?;
    if records != Some((true, true)) {
        return Err(Error::Unproven);
    }
    Ok(())
}
