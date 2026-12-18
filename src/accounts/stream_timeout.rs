use super::{
    Result,
    temp_rules::{Change, apply_on},
};
use crate::Store;
use sqlx::SqliteConnection;

async fn increment(
    db: &mut SqliteConnection,
    id: &str,
    now: i64,
    window: i64,
) -> std::result::Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO account_stream_timeouts(account_id,count,expires_at) VALUES(?1,1,?2+?3)
         ON CONFLICT(account_id) DO UPDATE SET
            count=CASE WHEN expires_at<=?2 THEN 1 ELSE count+1 END,
            expires_at=CASE WHEN expires_at<=?2 THEN excluded.expires_at ELSE expires_at END
         RETURNING count",
    )
    .bind(id)
    .bind(now)
    .bind(window)
    .fetch_one(db)
    .await
}

pub(crate) async fn observe(
    store: &Store,
    account_id: &str,
    credential_tag: &[u8],
    model: &str,
) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id WHERE d.account_id=? AND d.credential_tag=? AND a.deleted_at IS NULL)")
        .bind(account_id).bind(credential_tag).fetch_one(&mut *tx).await?;
    if !current {
        return Ok(());
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    configured_timeout(&mut tx, store, account_id, credential_tag, model, now).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn grok_idle(store: &Store, account: &super::openai_ws::Account) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
        WHERE a.id=? AND a.platform='grok' AND a.deleted_at IS NULL AND d.credential_tag=? AND a.proxy_id IS ?
        AND (a.proxy_id IS NULL OR EXISTS(SELECT 1 FROM current_upstream_proxies p WHERE p.id=a.proxy_id)))")
        .bind(&account.id).bind(&account.credential_tag).bind(account.proxy.as_ref().map(|p|p.id.as_str())).fetch_one(&mut *tx).await?;
    if !current {
        return Ok(());
    }
    if let Some(proxy) = &account.proxy
        && crate::proxies::migration_proxy_tag(&mut tx, &store.1, &proxy.id).await? != proxy.tag
    {
        return Ok(());
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    configured_timeout(
        &mut tx,
        store,
        &account.id,
        &account.credential_tag,
        &account.model,
        now,
    )
    .await?;
    apply_on(
        &mut tx,
        store,
        &account.id,
        &account.credential_tag,
        Change::Account {
            until: now + 120,
            reason: "grok stream idle timeout".into(),
        },
        now,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn configured_timeout(
    db: &mut SqliteConnection,
    store: &Store,
    account_id: &str,
    credential_tag: &[u8],
    model: &str,
    now: i64,
) -> Result<()> {
    let cfg = crate::settings::stream_timeout::load(db).await?;
    if !cfg.enabled || cfg.action == "none" {
        return Ok(());
    }
    let count = increment(db, account_id, now, cfg.threshold_window_minutes * 60).await?;
    if count >= cfg.threshold_count {
        let change = if cfg.action == "error" {
            Change::AuthError(format!(
                "Stream data interval timeout (repeated failures) for model: {}",
                model
            ))
        } else {
            let until = now + 60 * cfg.temp_unsched_minutes;
            let reason = serde_json::json!({"until_unix":until,"triggered_at_unix":now,"status_code":0,"matched_keyword":"stream_timeout","rule_index":-1,"error_message":format!("Stream data interval timeout for model: {}",model)});
            Change::Account {
                until,
                reason: reason.to_string(),
            }
        };
        apply_on(db, store, account_id, credential_tag, change, now).await?;
        sqlx::query("DELETE FROM account_stream_timeouts WHERE account_id=?")
            .bind(account_id)
            .execute(db)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    #[tokio::test]
    async fn window_expires_at_the_first_deadline_and_is_scoped_to_account() {
        let mut db = sqlx::SqliteConnection::connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query("CREATE TABLE upstream_accounts(id TEXT PRIMARY KEY)")
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO upstream_accounts VALUES ('a'),('b')")
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::raw_sql(include_str!(
            "../../migrations/0213_account_stream_timeouts.sql"
        ))
        .execute(&mut db)
        .await
        .unwrap();
        assert_eq!(increment(&mut db, "a", 100, 60).await.unwrap(), 1);
        assert_eq!(increment(&mut db, "a", 159, 300).await.unwrap(), 2);
        assert_eq!(increment(&mut db, "b", 159, 300).await.unwrap(), 1);
        assert_eq!(increment(&mut db, "a", 160, 300).await.unwrap(), 1);
        assert_eq!(increment(&mut db, "b", 160, 60).await.unwrap(), 2);
    }
}
