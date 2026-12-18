use super::{Error, Result, list, scheduling_fields::SchedulingFields};
use crate::{Store, settings::ScopedKeyPolicy};

use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, value::RawValue};
use sqlx::{Sqlite, Transaction};

pub(super) fn decode(bytes: &[u8]) -> Result<bool> {
    struct Schedule;
    impl<'de> Visitor<'de> for Schedule {
        type Value = Result<bool>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an account scheduling request")
        }

        fn visit_map<M: MapAccess<'de>>(
            self,
            mut map: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut enabled = Ok(false);
            while let Some(field) = map.next_key::<String>()? {
                if field.eq_ignore_ascii_case("schedulable")
                    || field
                        .strip_prefix('ſ')
                        .is_some_and(|s| s.eq_ignore_ascii_case("chedulable"))
                {
                    let value: &RawValue = map.next_value()?;
                    if enabled.is_ok() {
                        match value.get() {
                            "true" => enabled = Ok(true),
                            "false" => enabled = Ok(false),
                            "null" => {}
                            other => {
                                enabled = Err(Error::Bad(match other.as_bytes()[0] {
                                    b'"' => {
                                        "Invalid request: json: cannot unmarshal string into Go struct field SetSchedulableRequest.schedulable of type bool"
                                    }
                                    b'[' => {
                                        "Invalid request: json: cannot unmarshal array into Go struct field SetSchedulableRequest.schedulable of type bool"
                                    }
                                    b'{' => {
                                        "Invalid request: json: cannot unmarshal object into Go struct field SetSchedulableRequest.schedulable of type bool"
                                    }
                                    _ => {
                                        "Invalid request: json: cannot unmarshal number into Go struct field SetSchedulableRequest.schedulable of type bool"
                                    }
                                }))
                            }
                        }
                    }
                } else {
                    map.next_value::<IgnoredAny>()?;
                }
            }
            Ok(enabled)
        }
    }
    // Gin decodes a single JSON value, regardless of the request's content type.
    let mut input = serde_json::Deserializer::from_slice(bytes);
    let raw = <&RawValue>::deserialize(&mut input).map_err(|err| {
        Error::Bad(if bytes.iter().all(u8::is_ascii_whitespace) {
            "Invalid request: EOF"
        } else if err.is_eof() {
            "Invalid request: unexpected EOF"
        } else {
            "Invalid request"
        })
    })?;
    if raw.get() == "null" {
        return Ok(false);
    }
    serde_json::Deserializer::from_str(raw.get())
        .deserialize_map(Schedule)
        .map_err(|_| Error::Bad("Invalid request"))?
}

pub(super) async fn save(
    store: &Store,
    mut tx: Transaction<'_, Sqlite>,
    id: &str,
    enabled: bool,
) -> Result<Value> {
    let updated = SchedulingFields {
        schedulable: Some(enabled),
        ..Default::default()
    }
    .update(&mut tx, &store.1, id)
    .await?;
    let result = list::detail(&mut tx, store, id).await?;
    if !updated {
        return Err(Error::Storage);
    }
    super::record_change(&mut tx, id).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn scoped(
    store: &Store,
    tx: Transaction<'_, Sqlite>,
    policy: &ScopedKeyPolicy,
    raw: &str,
    bytes: &[u8],
) -> Result<Value> {
    let fields =
        super::edit::scoped::fields(bytes).map_err(|_| Error::Bad("仅支持 schedulable 字段"))?;
    if fields.len() != 1 || !fields.contains_key("schedulable") {
        return Err(Error::Bad("仅支持 schedulable 字段"));
    }
    super::edit::scoped::Patch::parse(&fields)?
        .apply(store, tx, raw, &[policy])
        .await
        .map_err(super::edit::scoped::public_error)
}
