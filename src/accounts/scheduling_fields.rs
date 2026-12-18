use super::{Error, Result, crypto, weekly};
use crate::auth::keys::Keys;
use sqlx::SqliteConnection;

#[derive(Default)]
pub(super) struct SchedulingFields {
    pub concurrency: Option<i64>,
    pub priority: Option<i64>,
    pub load_factor: Option<i64>,
    pub status: Option<String>,
    pub schedulable: Option<bool>,
}

impl SchedulingFields {
    pub fn requested(&self) -> bool {
        self.concurrency.is_some()
            || self.priority.is_some()
            || self.status.is_some()
            || self.schedulable.is_some()
            || self.load_factor.is_some()
    }

    pub fn prepare_bulk(&mut self) -> Result<()> {
        if self.load_factor.is_some_and(|v| v > 10000)
            || [self.concurrency, self.priority]
                .into_iter()
                .flatten()
                .any(|v| i32::try_from(v).is_err())
        {
            return Err(Error::Storage);
        }
        // The Go service drops a nonpositive load factor before calling its repository.
        self.load_factor = self.load_factor.filter(|v| *v > 0);
        Ok(())
    }

    pub async fn update(&self, db: &mut SqliteConnection, keys: &Keys, id: &str) -> Result<bool> {
        let envelope: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT d.envelope FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id
             WHERE a.id=? AND a.deleted_at IS NULL",
        ).bind(id).fetch_optional(&mut *db).await?;
        let Some(envelope) = envelope else {
            return Ok(false);
        };
        let mut fields = crypto::open(keys, id, &envelope)?;
        let protection = fields
            .extra
            .as_ref()
            .and_then(|e| e.get("anti_degrade"))
            .and_then(|p| p.get("enabled"));
        let protected =
            protection.is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true"));
        let concurrency = self
            .concurrency
            .map(|v| if protected && v <= 0 { 16 } else { v });
        let changed_envelope = if let Some(value) = concurrency
            && fields
                .extra
                .as_ref()
                .is_some_and(super::protection::native_concurrency)
        {
            super::protection::sync_cap(fields.extra.as_mut(), value);
            Some(crypto::seal(keys, id, &fields)?)
        } else {
            None
        };
        let updated: String = sqlx::query_scalar(
            "UPDATE upstream_account_data SET concurrency=coalesce(?,concurrency),priority=coalesce(?,priority),
             envelope=coalesce(?,envelope),load_factor=coalesce(?,load_factor),status=coalesce(?,status),schedulable=coalesce(?,schedulable),
             updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=? RETURNING updated_at",
        ).bind(concurrency).bind(self.priority).bind(changed_envelope).bind(self.load_factor).bind(&self.status)
        .bind(self.schedulable).bind(id).fetch_one(&mut *db).await?;
        weekly::save(db, id, fields.extra.as_ref(), &updated).await?;
        Ok(true)
    }
}
