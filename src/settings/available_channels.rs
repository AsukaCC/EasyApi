use crate::Store;
use serde::Serialize;
use sqlx::SqliteConnection;

const ENABLED: &str = "available_channels_enabled";
const VISIBLE: &str = "available_channels_user_visible";
impl Store {
    pub const AVAILABLE_CHANNEL_KEYS: [&'static str; 2] = [ENABLED, VISIBLE];
}

#[derive(Serialize)]
pub(crate) struct Settings {
    pub(crate) available_channels_enabled: bool,
    pub(crate) available_channels_user_visible: bool,
}
// Public settings describe the site. A signed-in profile must also have
// access to at least one of the groups listed by available_channel_groups.
pub(crate) async fn configured_for(
    db: &mut SqliteConnection,
    owner: Option<&str>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM model_channels c
         JOIN model_channel_groups cg ON cg.channel_id=c.id
         JOIN managed_groups g ON g.id=cg.group_id
         WHERE c.status='active' AND g.status='active' AND g.platform='openai'
         AND g.subscription_type='standard' AND g.deleted_at IS NULL
         AND (?1 IS NULL OR g.is_exclusive=0 OR EXISTS (
             SELECT 1 FROM user_allowed_groups a WHERE a.user_id=?1 AND a.group_id=g.id)))",
    )
    .bind(owner)
    .fetch_one(db)
    .await
}

pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Settings, sqlx::Error> {
    let configured = configured_for(db, None).await?;
    Ok(Settings {
        available_channels_enabled: configured,
        available_channels_user_visible: configured,
    })
}
