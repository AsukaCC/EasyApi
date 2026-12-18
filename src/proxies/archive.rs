use super::{Error, Result, repo};
use crate::{Store, auth::Subject};
use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::{Value, json};
use uuid::Uuid;

const IN_USE: &str = "proxy is in use by accounts";

/// The upstream count includes inactive accounts, but excludes archived accounts
/// and indirect fallback bindings. Serialize it with the write and new imports.
async fn archive(store: &Store, who: &Subject, id: &str) -> Result<bool> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    repo::authorize_write(&mut tx, who).await?;
    let in_use: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM upstream_accounts WHERE proxy_id=? AND deleted_at IS NULL)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if !in_use {
        sqlx::query(
            "UPDATE upstream_proxies SET deleted_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'),
             updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND deleted_at IS NULL",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(!in_use)
}

pub(super) async fn single(store: &Store, who: &Subject, id: &str) -> Result<Value> {
    if archive(store, who, id).await? {
        Ok(json!({"message":"Proxy deleted successfully"}))
    } else {
        Err(Error::ProxyFailure(
            axum::http::StatusCode::CONFLICT,
            "PROXY_IN_USE",
            IN_USE,
        ))
    }
}

// The bulk handler passes each string directly to PostgreSQL. Its UUID input
// allows optional braces and optional separators after any four hex digits.
pub(crate) fn database_uuid(raw: &str) -> Option<Uuid> {
    let input = if let Some(rest) = raw.strip_prefix('{') {
        rest.strip_suffix('}')?
    } else {
        raw
    };
    let mut digits = [0u8; 32];
    let mut groups = input.split('-').peekable();
    let mut offset = 0;
    while let Some(group) = groups.next() {
        if group.is_empty()
            || !group.as_bytes().iter().all(u8::is_ascii_hexdigit)
            || (groups.peek().is_some() && !group.len().is_multiple_of(4))
        {
            return None;
        }
        digits
            .get_mut(offset..offset + group.len())?
            .copy_from_slice(group.as_bytes());
        offset += group.len();
    }
    if offset != digits.len() {
        return None;
    }
    Uuid::parse_str(std::str::from_utf8(&digits).ok()?).ok()
}

/// Gin explicitly selects JSON regardless of media type. Go struct field
/// matching ignores case and later occurrences replace earlier values.
pub(super) fn parse_ids(bytes: &[u8]) -> Result<Vec<Option<String>>> {
    struct BatchFields;
    impl<'de> Visitor<'de> for BatchFields {
        type Value = Option<Vec<Option<String>>>;

        fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            out.write_str("an object containing ids")
        }

        fn visit_map<M: MapAccess<'de>>(
            self,
            mut fields: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut ids = None;
            while let Some(key) = fields.next_key::<String>()? {
                if key.eq_ignore_ascii_case("ids") {
                    ids = fields.next_value()?;
                } else {
                    fields.next_value::<IgnoredAny>()?;
                }
            }
            Ok(ids)
        }

        fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Self::Value, E> {
            Ok(None)
        }
    }
    let mut json = serde_json::Deserializer::from_slice(bytes);
    let ids = json
        .deserialize_any(BatchFields)
        .map_err(|_| Error::Bad("Invalid request"))?;
    json.end().map_err(|_| Error::Bad("Invalid request"))?;
    let ids = ids.ok_or(Error::Bad("Invalid request: Key: 'BatchDeleteRequest.IDs' Error:Field validation for 'IDs' failed on the 'required' tag"))?;
    if ids.is_empty() {
        return Err(Error::Bad(
            "Invalid request: Key: 'BatchDeleteRequest.IDs' Error:Field validation for 'IDs' failed on the 'min' tag",
        ));
    }
    Ok(ids)
}

pub(super) async fn batch(store: &Store, who: &Subject, ids: Vec<Option<String>>) -> Result<Value> {
    let mut deleted: Option<Vec<String>> = None;
    let mut skipped: Option<Vec<Value>> = None;
    for raw in ids {
        let raw = raw.unwrap_or_default();
        let reason = if let Some(id) = database_uuid(&raw) {
            match archive(store, who, &id.to_string()).await {
                Ok(true) => {
                    deleted.get_or_insert_with(Vec::new).push(raw);
                    continue;
                }
                Ok(false) => format!(
                    r#"error: code=409 reason="PROXY_IN_USE" message="{IN_USE}" metadata=map[]"#
                ),
                Err(Error::Storage) => "Account or proxy storage unavailable".to_owned(),
                Err(err) => return Err(err),
            }
        } else {
            // Keep the id in its public result field. Do not repeat untrusted input in error text.
            "invalid input syntax for type uuid".to_owned()
        };
        skipped
            .get_or_insert_with(Vec::new)
            .push(json!({"id":raw,"reason":reason}));
    }
    Ok(json!({"deleted_ids":deleted,"skipped":skipped}))
}
