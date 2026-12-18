//! Apply the source account's transient limits only in its first successful binding transaction.
use super::{Origin, Result};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(super) async fn restore(
    db: &mut SqliteConnection,
    origin: &Origin,
    account: &str,
) -> Result<Option<Value>> {
    let source_account = origin.source_account_id.to_string();
    let inventory: Option<(i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT CAST(round(unixepoch('subsec')*1000) AS INTEGER),
            (SELECT count(*) FROM legacy_anthropic_rpm WHERE account_id=?1),
            (SELECT count(*) FROM legacy_anthropic_sessions WHERE account_id=?1),
            (SELECT count(*) FROM legacy_anthropic_bindings WHERE account_id=?1)
         FROM legacy_account_creation_manifest WHERE source_id=?2",
    )
    .bind(&source_account)
    .bind(origin.source_id.to_string())
    .fetch_optional(&mut *db)
    .await?;
    let Some((now_ms, minute_rows, members, bindings)) = inventory else {
        return Ok(None);
    };
    if (minute_rows, members, bindings) == (0, 0, 0) {
        return Ok(None);
    }

    let rpm = sqlx::query_scalar::<_, i64>(
        "INSERT INTO anthropic_account_rpm(account_id,minute,requests)
         SELECT ?1,minute,requests FROM legacy_anthropic_rpm
         WHERE account_id=?2 AND minute=?3/60000 RETURNING requests",
    )
    .bind(account)
    .bind(&source_account)
    .bind(now_ms)
    .fetch_optional(&mut *db)
    .await?;
    let bucket = sqlx::query(
        "INSERT INTO anthropic_session_buckets(account_id,expires_at,imported_expires_ms)
         SELECT ?1,expires_ms/1000+(expires_ms%1000<>0),expires_ms
         FROM legacy_anthropic_session_buckets WHERE account_id=?2 AND expires_ms>?3",
    )
    .bind(account)
    .bind(&source_account)
    .bind(now_ms)
    .execute(&mut *db)
    .await?;
    let restored_members = if bucket.rows_affected() == 1 {
        sqlx::query(
            "INSERT INTO anthropic_account_sessions(account_id,session_tag,last_seen)
            SELECT ?1,session_tag,last_seen FROM legacy_anthropic_sessions WHERE account_id=?2",
        )
        .bind(account)
        .bind(&source_account)
        .execute(&mut *db)
        .await?
        .rows_affected()
    } else {
        0
    };
    let valid_bindings: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM legacy_anthropic_bindings WHERE account_id=? AND expires_ms>?",
    )
    .bind(&source_account)
    .bind(now_ms)
    .fetch_one(&mut *db)
    .await?;
    // A live destination binding may have served traffic before the operator imports this account.
    let restored_bindings = sqlx::query(
        "INSERT INTO anthropic_session_bindings(group_key,session_tag,account_id,expires_at,imported_expires_ms)
         SELECT group_key,session_tag,?1,expires_ms/1000+(expires_ms%1000<>0),expires_ms
         FROM legacy_anthropic_bindings WHERE account_id=?2 AND expires_ms>?3
         ON CONFLICT(group_key,session_tag) DO UPDATE SET account_id=excluded.account_id,
            expires_at=excluded.expires_at,imported_expires_ms=excluded.imported_expires_ms
         WHERE anthropic_session_bindings.expires_at<=?3/1000
            OR anthropic_session_bindings.imported_expires_ms<=?3",
    ).bind(account).bind(&source_account).bind(now_ms).execute(db).await?.rows_affected();
    Ok(Some(json!({
        "as_of_ms":now_ms,
        "rpm_buckets_sampled":minute_rows,
        "restored_minute_requests":rpm,
        "sessions_sampled":members,
        "session_members_restored":restored_members,
        "bindings_expired":bindings-valid_bindings,
        "bindings_restored":restored_bindings,
        "bindings_kept_on_destination":valid_bindings as u64-restored_bindings,
    })))
}
