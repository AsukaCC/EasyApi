use super::{
    Error,
    config::{Document, stored},
};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    settings::channel_monitor,
};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(super) async fn authorize(
    db: &mut SqliteConnection,
    actor: &AdminCredential,
) -> Result<String, Error> {
    let owner = actor.actor_on(db, ScopedPermission::FullAccess).await?;
    if !crate::admin_compliance::accepted_on(db, &owner).await? {
        return Err(Error::Locked);
    }
    if !channel_monitor::read(db)
        .await?
        .runtime
        .channel_monitor_enabled
    {
        return Err(Error::Disabled);
    }
    Ok(owner)
}
pub(super) async fn document(db: &mut SqliteConnection) -> Result<Document, Error> {
    let raw: String =
        sqlx::query_scalar("SELECT document FROM channel_monitor_config WHERE singleton=1")
            .fetch_one(db)
            .await?;
    stored(&raw)
}
#[derive(serde::Serialize)]
pub(super) struct Versioned {
    #[serde(flatten)]
    pub doc: Document,
    version: i64,
    enabled: bool,
    updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    updated_by: Option<String>,
}
pub(super) async fn load(db: &mut SqliteConnection) -> Result<Versioned, Error> {
    let (version,raw,updated,owner):(i64,String,String,Option<String>)=sqlx::query_as(
        "SELECT version,document,updated_at,updated_by FROM channel_monitor_config WHERE singleton=1"
    ).fetch_one(db).await?;
    Ok(Versioned {
        doc: stored(&raw)?,
        version,
        enabled: true,
        updated_at: updated,
        updated_by: owner,
    })
}
pub(super) async fn get(store: &Store, actor: &AdminCredential) -> Result<Value, Error> {
    let mut tx = store.0.begin().await?;
    authorize(&mut tx, actor).await?;
    let value = load(&mut tx).await?;
    tx.commit().await?;
    Ok(json!(value))
}
pub(super) async fn save(
    store: &Store,
    actor: &AdminCredential,
    input: Option<Value>,
) -> Result<Value, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = authorize(&mut tx, actor).await?;
    let invalid = || Error::Invalid("invalid channel monitor v2 config".into());
    let mut doc: Document = serde_json::from_value::<Option<Document>>(input.ok_or_else(invalid)?)
        .map_err(|_| invalid())?
        .unwrap_or_default();
    doc.normalize()?;
    let at = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
    let result=sqlx::query("UPDATE channel_monitor_config SET document=?,updated_by=?,updated_at=?,version=version+1,source_enabled=1,pristine=0 WHERE singleton=1 AND version=?")
        .bind(serde_json::to_string(&doc).map_err(|_|Error::Storage)?).bind(owner).bind(at).bind(doc.version).execute(&mut *tx).await?;
    if result.rows_affected() == 0 {
        return Err(Error::Conflict);
    }
    let value = load(&mut tx).await?;
    tx.commit().await?;
    store.13.notify_one();
    Ok(json!(value))
}
