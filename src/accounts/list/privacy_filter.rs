use bigdecimal::BigDecimal;
use serde_json::Value;

pub(super) fn matches(value: Option<&Value>, mode: &str) -> bool {
    if mode == "__unset__" {
        return value.is_none() || value.and_then(Value::as_str) == Some("");
    }
    match value {
        None | Some(Value::Null) => false,
        Some(Value::String(text)) => text == mode,
        Some(value) => jsonb_prefix(value, mode) == Some(""),
    }
}

// PostgreSQL ->> exposes jsonb's display format for a non-string field.
// Consume the query text so an exponent cannot expand past the comparison budget.
fn jsonb_prefix<'a>(value: &Value, text: &'a str) -> Option<&'a str> {
    match value {
        Value::Null => text.strip_prefix("null"),
        Value::Bool(v) => text.strip_prefix(if *v { "true" } else { "false" }),
        Value::String(v) => text.strip_prefix(&serde_json::to_string(v).ok()?),
        Value::Number(v) => {
            let number: BigDecimal = v.to_string().parse().ok()?;
            let scale = number.fractional_digit_count();
            if scale.unsigned_abs() > text.len() as u64 {
                return None;
            }
            text.strip_prefix(&number.to_plain_string())
        }
        Value::Array(items) => {
            let mut rest = text.strip_prefix('[')?;
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    rest = rest.strip_prefix(", ")?;
                }
                rest = jsonb_prefix(item, rest)?;
            }
            rest.strip_prefix(']')
        }
        Value::Object(object) => {
            let mut rest = text.strip_prefix('{')?;
            let mut entries: Vec<_> = object.iter().collect();
            entries.sort_unstable_by_key(|(key, _)| (key.len(), *key));
            for (i, (key, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    rest = rest.strip_prefix(", ")?;
                }
                rest = rest
                    .strip_prefix(&serde_json::to_string(key).ok()?)?
                    .strip_prefix(": ")?;
                rest = jsonb_prefix(item, rest)?;
            }
            rest.strip_prefix('}')
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_postgres_jsonb_text_of_legacy_values() {
        let value = serde_json::from_str(r#"{"aa":1.20e-1,"z":[false,null,"x"]}"#).unwrap();
        assert!(matches(
            Some(&value),
            r#"{"z": [false, null, "x"], "aa": 0.120}"#
        ));
        assert!(!matches(
            Some(&value),
            r#"{"aa":0.120,"z":[false,null,"x"]}"#
        ));
    }
}
