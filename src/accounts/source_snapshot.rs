//! Restore source-bound account extras before the first backup import.
use super::{
    Error, Result, crypto,
    dto::{Object, Row},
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

fn context(source: Uuid, account: Uuid) -> String {
    format!("legacy-account-fingerprint/{source}/{account}")
}

fn conflict() -> Error {
    Error::ProxyFailure(
        StatusCode::CONFLICT,
        "MIGRATION_ACCOUNT_FINGERPRINT_CONFLICT",
        "Current model fingerprint differs from the source snapshot",
    )
}

pub(super) async fn restore(
    db: &mut SqliteConnection,
    keys: &Keys,
    source: Uuid,
    account: Uuid,
    row: &mut Row,
) -> Result<()> {
    type Record = (String, String, Option<Vec<u8>>);
    let record: Option<Record> = sqlx::query_as(
        "SELECT platform, account_type, fingerprint_snapshot FROM legacy_account_kinds
         WHERE account_id=? AND EXISTS(SELECT 1 FROM legacy_account_creation_manifest WHERE source_id=?)")
        .bind(account.to_string()).bind(source.to_string()).fetch_optional(db).await?;
    let Some((platform, kind, Some(bytes))) = record else {
        return Ok(());
    };
    if platform != row.platform || kind != row.kind {
        return Err(conflict());
    }
    let saved: Object = if bytes.is_empty() {
        Object::new()
    } else {
        crypto::open_json(keys, &context(source, account), &bytes)?
    };
    if let Some(supplied) = row.extra.as_ref().and_then(|extra| extra.get("model_fingerprint"))
        && !saved.get("model_fingerprint").is_some_and(|original| equivalent(original, supplied))
    {
        return Err(conflict());
    }
    if !saved.is_empty() {
        row.extra.get_or_insert_with(Object::new).extend(saved);
    }
    Ok(())
}

#[cfg(feature = "legacy-postgres")]
impl crate::Store {
    pub async fn archive_account_fingerprint(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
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
                    .all(|key| key == "model_fingerprint"),
            "unexpected account snapshot fields"
        );
        let context = context(source, record.account);
        let plain = zeroize::Zeroizing::new(serde_json::to_vec(&record.values)?);
        let sealed = crypto::seal_bytes(&self.1, &context, &plain)
            .map_err(|_| anyhow::anyhow!("cannot seal account snapshot"))?;
        let bytes: Vec<u8> = sqlx::query_scalar(
            "UPDATE legacy_account_kinds SET fingerprint_snapshot=? WHERE account_id=? AND fingerprint_snapshot=x''
             AND EXISTS(SELECT 1 FROM legacy_account_creation_manifest WHERE source_id=?) RETURNING fingerprint_snapshot",
        )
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
