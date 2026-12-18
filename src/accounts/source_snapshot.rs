//! Restore source-bound account extras before the first backup import.
use super::{
    Error, Result, crypto,
    dto::{Object, Row},
    protection::legacy,
};
use crate::auth::keys::Keys;
use axum::http::StatusCode;
use bigdecimal::BigDecimal;
use serde_json::Value;
use sqlx::SqliteConnection;
use uuid::Uuid;

// PostgreSQL jsonb preserves a decimal's scale. The legacy JSON exporter may omit it.
pub(super) fn equivalent(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            x == y
                || x.as_str()
                    .parse::<BigDecimal>()
                    .ok()
                    .zip(y.as_str().parse::<BigDecimal>().ok())
                    .is_some_and(|(x, y)| x == y)
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, value)| y.get(key).is_some_and(|v| equivalent(value, v)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| equivalent(x, y))
        }
        _ => a == b,
    }
}

#[derive(Clone, Copy)]
enum Snapshot {
    Protection,
    Fingerprint,
}

impl Snapshot {
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Protection => legacy::FIELDS,
            Self::Fingerprint => &["model_fingerprint"],
        }
    }
    fn context(self, source: Uuid, account: Uuid) -> String {
        let name = match self {
            Self::Protection => "protection",
            Self::Fingerprint => "fingerprint",
        };
        format!("legacy-account-{name}/{source}/{account}")
    }
    fn conflict(self) -> Error {
        match self {
            Self::Protection => Error::ProxyFailure(
                StatusCode::CONFLICT,
                "MIGRATION_ACCOUNT_PROTECTION_CONFLICT",
                "Account protection settings differ from the source snapshot",
            ),
            Self::Fingerprint => Error::ProxyFailure(
                StatusCode::CONFLICT,
                "MIGRATION_ACCOUNT_FINGERPRINT_CONFLICT",
                "Current model fingerprint differs from the source snapshot",
            ),
        }
    }

    fn merge(self, keys: &Keys, context: &str, bytes: &[u8], row: &mut Row) -> Result<()> {
        let saved: Object = if bytes.is_empty() {
            Object::new()
        } else {
            crypto::open_json(keys, context, bytes)?
        };
        for &field in self.fields() {
            if let Some(supplied) = row.extra.as_ref().and_then(|extra| extra.get(field)) {
                let original = saved.get(field).ok_or_else(|| self.conflict())?;
                let matches = match self {
                    Self::Protection => legacy::matches_source(field, original, supplied),
                    Self::Fingerprint => equivalent(original, supplied),
                };
                if !matches {
                    return Err(self.conflict());
                }
            }
        }
        if !saved.is_empty() {
            row.extra.get_or_insert_with(Object::new).extend(saved);
        }
        Ok(())
    }
}

pub(super) async fn restore(
    db: &mut SqliteConnection,
    keys: &Keys,
    source: Uuid,
    account: Uuid,
    row: &mut Row,
) -> Result<()> {
    type Record = (String, String, Option<Vec<u8>>, Option<Vec<u8>>);
    let record: Option<Record> = sqlx::query_as(
        "SELECT platform, account_type, protection_snapshot, fingerprint_snapshot FROM legacy_account_kinds
         WHERE account_id=? AND EXISTS(SELECT 1 FROM legacy_account_creation_manifest WHERE source_id=?)")
        .bind(account.to_string()).bind(source.to_string()).fetch_optional(db).await?;
    if let Some((platform, kind, protection, fingerprint)) = record {
        for (snapshot, bytes) in [
            (Snapshot::Protection, protection),
            (Snapshot::Fingerprint, fingerprint),
        ] {
            if let Some(bytes) = bytes {
                if platform != row.platform || kind != row.kind {
                    return Err(snapshot.conflict());
                }
                snapshot.merge(keys, &snapshot.context(source, account), &bytes, row)?;
            }
        }
    }
    Ok(())
}

#[cfg(feature = "legacy-postgres")]
impl crate::Store {
    pub const LEGACY_PROTECTION_FIELDS: &'static [&'static str] = legacy::FIELDS;
    pub async fn archive_account_protection(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
        frame: &[u8],
    ) -> anyhow::Result<()> {
        self.archive_account_snapshot(db, source, Snapshot::Protection, frame)
            .await
    }
    pub async fn archive_account_fingerprint(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
        frame: &[u8],
    ) -> anyhow::Result<()> {
        self.archive_account_snapshot(db, source, Snapshot::Fingerprint, frame)
            .await
    }
    async fn archive_account_snapshot(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
        snapshot: Snapshot,
        frame: &[u8],
    ) -> anyhow::Result<()> {
        #[derive(serde::Deserialize)]
        struct Record {
            account: Uuid,
            values: Object,
        }
        let record: Record = serde_json::from_slice(frame)
            .map_err(|_| anyhow::anyhow!("invalid account snapshot source frame"))?;
        anyhow::ensure!(
            !record.values.is_empty()
                && record
                    .values
                    .keys()
                    .all(|key| snapshot.fields().contains(&key.as_str())),
            "unexpected account snapshot fields"
        );
        let context = snapshot.context(source, record.account);
        let plain = zeroize::Zeroizing::new(serde_json::to_vec(&record.values)?);
        let sealed = crypto::seal_bytes(&self.1, &context, &plain)
            .map_err(|_| anyhow::anyhow!("cannot seal account snapshot"))?;
        let column = match snapshot {
            Snapshot::Protection => "protection_snapshot",
            Snapshot::Fingerprint => "fingerprint_snapshot",
        };
        let sql = format!("UPDATE legacy_account_kinds SET {column}=? WHERE account_id=? AND {column}=x''
            AND EXISTS(SELECT 1 FROM legacy_account_creation_manifest WHERE source_id=?) RETURNING {column}");
        let bytes: Vec<u8> = sqlx::query_scalar(&sql)
            .bind(sealed)
            .bind(record.account.to_string())
            .bind(source.to_string())
            .fetch_one(db)
            .await?;
        let restored: Object = crypto::open_json(&self.1, &context, &bytes)
            .map_err(|_| anyhow::anyhow!("cannot verify account snapshot"))?;
        anyhow::ensure!(
            restored == record.values,
            "account snapshot readback mismatch"
        );
        Ok(())
    }
}
