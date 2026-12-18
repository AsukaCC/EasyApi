use axum::{Json, http::StatusCode};
use serde::{
    Deserialize, Deserializer,
    de::{IgnoredAny, MapAccess, Visitor},
};
use serde_json::{Value, json, value::RawValue};

// Keep repeated fields in wire order. Go's []string decoder can reuse earlier
// elements when a later occurrence contains null.
struct Lists;
impl<'de> Visitor<'de> for Lists {
    type Value = Vec<&'de RawValue>;
    fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("a batch account request")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut fields: M,
    ) -> std::result::Result<Self::Value, M::Error> {
        let mut lists = Vec::new();
        while let Some(key) = fields.next_key::<String>()? {
            if key.eq_ignore_ascii_case("account_ids")
                || key
                    .strip_suffix('ſ')
                    .is_some_and(|s| s.eq_ignore_ascii_case("account_id"))
            {
                lists.push(fields.next_value()?);
            } else {
                fields.next_value::<IgnoredAny>()?;
            }
        }
        Ok(lists)
    }
}

fn type_error(v: &Value, target: &str) -> String {
    let kind = match v {
        Value::Array(_) => "array",
        Value::Object(_) => "object",
        Value::String(_) => "string",
        Value::Number(_) => "number",
        Value::Bool(_) => "bool",
        Value::Null => "null",
    };
    format!("Invalid request: json: cannot unmarshal {kind} into Go {target}")
}

pub(super) fn decode(bytes: &[u8]) -> std::result::Result<Vec<String>, String> {
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let first = <&RawValue>::deserialize(&mut de)
        .map_err(|err| {
            if bytes.iter().all(u8::is_ascii_whitespace) {
                "Invalid request: EOF"
            } else if err.is_eof() {
                "Invalid request: unexpected EOF"
            } else {
                "Invalid request"
            }
        })?
        .get();
    let required = "account_ids is required";
    if first == "null" {
        return Err(required.into());
    }
    if !first.starts_with('{') {
        let value = serde_json::from_str(first).map_err(|_| "Invalid request")?;
        return Err(type_error(
            &value,
            r#"value of type struct { AccountIDs []string "json:\"account_ids\"" }"#,
        ));
    }
    let lists = serde_json::Deserializer::from_str(first)
        .deserialize_map(Lists)
        .map_err(|_| "Invalid request")?;
    let mut ids = Vec::new();
    let mut len = 0;
    for list in lists {
        let v: Value = serde_json::from_str(list.get()).map_err(|_| "Invalid request")?;
        let elements = match v {
            Value::Null => Vec::new(),
            Value::Array(entries) => entries,
            other => {
                return Err(type_error(
                    &other,
                    "struct field .account_ids of type []string",
                ));
            }
        };
        len = elements.len();
        if len == 0 {
            ids.clear();
        }
        if ids.len() < len {
            ids.resize_with(len, String::new);
        }
        for (slot, value) in ids.iter_mut().zip(elements) {
            match value {
                Value::String(id) => *slot = id,
                Value::Null => {}
                other => {
                    return Err(type_error(
                        &other,
                        "struct field .account_ids of type string",
                    ));
                }
            }
        }
    }
    if len == 0 {
        return Err(required.into());
    }
    ids.truncate(len);
    Ok(ids)
}

pub(super) fn parse(bytes: &[u8]) -> Result<Vec<String>, (StatusCode, Json<Value>)> {
    decode(bytes).map_err(|message| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"code":400,"message":message})),
        )
    })
}
