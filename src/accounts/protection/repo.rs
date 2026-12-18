use super::{Error, Mode, Object, Operation, Result, Store, enabled, restore};
use crate::accounts::{crypto, record_change, weekly};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
pub(super) struct Account {
    pub(super) platform: String,
    pub(super) account_type: String,
    pub(super) parent_account_id: Option<String>,
    pub(super) concurrency: i64,
    pub(super) envelope: Vec<u8>,
    pub(super) proxy_id: Option<String>,
    pub(super) updated_at: String,
}

pub(super) async fn load(db: &mut SqliteConnection, id: &str) -> Result<Account> {
    sqlx::query_as("SELECT a.platform,a.account_type,a.parent_account_id,a.proxy_id,d.concurrency,d.updated_at,d.envelope
        FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL")
        .bind(id).fetch_optional(db).await?.ok_or(Error::AccountNotFound)
}

pub(super) async fn change(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    op: Operation,
) -> Result<()> {
    let row = load(db, id).await?;
    let mut fields = crypto::open(&store.1, id, &row.envelope)?;
    let extra = fields.extra.get_or_insert_with(Object::new);
    let mut concurrency = row.concurrency;
    match op {
        Operation::Integrity(mode) => {
            if row.platform != "openai" {
                return Err(Error::Bad("Integrity checks require an OpenAI account"));
            }
            let mode = match mode {
                Mode::Off => "off",
                Mode::Observe => "observe",
                Mode::Enforce => "enforce",
            };
            extra.insert(super::INTEGRITY_MODE.into(), mode.into());
        }
        Operation::Toggle {
            enabled: wanted, ..
        } if wanted == enabled(extra) => return Ok(()),
        Operation::Toggle { enabled: false, .. } => restore(extra)?,
        Operation::Toggle { enabled: true, .. } => {
            if row.parent_account_id.is_none()
                && super::needs_specialized_policy(&row.platform, &row.account_type, Some(extra))
            {
                return Err(super::STRATEGY_UNAVAILABLE);
            }
            concurrency = super::enable_generic(extra, concurrency);
        }
    }
    super::validate_integrity(fields.extra.as_ref()).map_err(super::invalid_integrity)?;
    let envelope = crypto::seal(&store.1, id, &fields)?;
    let updated:String=sqlx::query_scalar("UPDATE upstream_account_data SET envelope=?,concurrency=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=? RETURNING updated_at")
        .bind(envelope).bind(concurrency).bind(id).fetch_one(&mut *db).await?;
    weekly::save(db, id, fields.extra.as_ref(), &updated).await?;
    record_change(db, id).await
}
