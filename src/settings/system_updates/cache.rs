use super::github::{REPOSITORY, Release};
use sqlx::SqlitePool;

pub(super) fn now_us() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}

pub(super) async fn read(db: &SqlitePool) -> Option<Release> {
    let (tag_name, info): (String, String) = sqlx::query_as(
        "SELECT tag_name,release_info FROM system_release_cache WHERE repository=? AND fetched_us>?"
    ).bind(REPOSITORY).bind(now_us() - 1_200_000_000).fetch_optional(db).await.ok()??;
    Some(Release {
        tag_name,
        info: serde_json::from_str(&info).ok()?,
        ..Release::default()
    })
}

pub(super) async fn save(
    db: &SqlitePool,
    requested_us: i64,
    release: &Release,
) -> Result<(), sqlx::Error> {
    let info = serde_json::to_string(&release.info)
        .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    sqlx::query(
        "INSERT INTO system_release_cache(repository,requested_us,fetched_us,tag_name,release_info)
        VALUES(?,?,?,?,?) ON CONFLICT(repository) DO UPDATE SET requested_us=excluded.requested_us,
        fetched_us=excluded.fetched_us,tag_name=excluded.tag_name,release_info=excluded.release_info
        WHERE system_release_cache.requested_us<=excluded.requested_us",
    )
    .bind(REPOSITORY)
    .bind(requested_us)
    .bind(now_us())
    .bind(&release.tag_name)
    .bind(info)
    .execute(db)
    .await?;
    Ok(())
}
