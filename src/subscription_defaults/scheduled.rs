use super::{Result, Store, Tz, drain};

/// Recover interrupted user creations in bounded, source-ordered batches.
pub async fn recover_jobs(store: &Store, zone: Tz, after: &mut String) -> Result<()> {
    let owners:Vec<String>=sqlx::query_scalar("SELECT DISTINCT user_id FROM default_subscription_jobs WHERE outcome IS NULL AND user_id>? ORDER BY user_id LIMIT 16").bind(&*after).fetch_all(&store.0).await?;
    for owner in &owners {
        if drain(store, owner, 16, zone).await.is_err() {
            eprintln!("Default subscription work deferred; retrying on a later pass");
        }
    }
    *after = if owners.len() == 16 {
        owners.last().cloned().unwrap_or_default()
    } else {
        String::new()
    };
    Ok(())
}
