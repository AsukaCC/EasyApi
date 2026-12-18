use super::{Error, Result, repo, rows};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(super) async fn read(
    db: &mut SqliteConnection,
    id: &str,
    include_deleted: bool,
) -> Result<Value> {
    let visible: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND (? OR deleted_at IS NULL))",
    )
    .bind(id)
    .bind(include_deleted)
    .fetch_one(&mut *db)
    .await?;
    if !visible {
        return Err(Error::NotFound);
    }
    // The upstream include-deleted lookup skips service enrichments even for a live user.
    let last_used = if include_deleted {
        None
    } else {
        let history = repo::history_source(db).await?;
        sqlx::query_scalar::<_, Option<i64>>(&format!(
            "SELECT max(measured_us) FROM {history} WHERE user_id=?"
        ))
        .bind(id)
        .fetch_one(&mut *db)
        .await?
    };
    let query = format!(
        "{},? AS last_used_us FROM users u JOIN user_directory_profiles d ON d.user_id=u.id JOIN wallet_balances w ON w.user_id=u.id WHERE u.id=?",
        repo::COLUMNS
    );
    let row = sqlx::query_as(&query)
        .bind(last_used)
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    let projection = if include_deleted {
        rows::Projection::BaseDetail
    } else {
        rows::Projection::Detail
    };
    rows::assemble(db, vec![row], projection)
        .await?
        .pop()
        .ok_or(Error::Data)
}
