use serde_json::{Map, Value};

pub(crate) struct PoolMode {
    limit: u8,
    codes: Vec<u16>,
}

fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|v| v as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Only expose numeric pool settings from imported API-key credentials.
pub(in crate::accounts) fn editor_field(name: &str, value: &Value) -> Option<bool> {
    Some(match name {
        "pool_mode" => value.is_boolean(),
        "pool_mode_retry_count" => integer(value).is_some(),
        "pool_mode_retry_status_codes" => value.as_array().is_some_and(|codes| {
            codes
                .iter()
                .all(|v| integer(v).is_some_and(|code| (100..=599).contains(&code)))
        }),
        _ => return None,
    })
}

impl PoolMode {
    pub(in crate::accounts) fn read(credentials: &Map<String, Value>) -> Option<Self> {
        if credentials.get("pool_mode").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        let limit = credentials
            .get("pool_mode_retry_count")
            .and_then(integer)
            .unwrap_or(3)
            .clamp(0, 10) as u8;
        let codes = credentials
            .get("pool_mode_retry_status_codes")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(integer)
                    .filter(|n| (100..=599).contains(n))
                    .map(|n| n as u16)
                    .collect()
            })
            .unwrap_or_else(|| vec![401, 403, 429]);
        Some(Self { limit, codes })
    }
    pub(crate) fn limit(&self) -> u8 {
        self.limit
    }
    pub(crate) fn retries(&self, status: u16) -> Option<u8> {
        self.codes.contains(&status).then_some(self.limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pool_defaults_overrides_and_empty_lists() {
        for (fields, status, expected) in [
            (json!({}), 401, Some(3)),
            (json!({"pool_mode_retry_status_codes":null}), 500, None),
            (json!({"pool_mode_retry_count":" 25 "}), 403, Some(10)),
            (json!({"pool_mode_retry_count":-2}), 429, Some(0)),
            (json!({"pool_mode_retry_count":"invalid"}), 401, Some(3)),
            (json!({"pool_mode_retry_status_codes":[]}), 401, None),
            (
                json!({"pool_mode_retry_status_codes":[" 502 ",502,999,"no"]}),
                502,
                Some(3),
            ),
        ] {
            let mut fields = fields.as_object().unwrap().clone();
            assert!(PoolMode::read(&fields).is_none());
            fields.insert("pool_mode".into(), true.into());
            assert_eq!(PoolMode::read(&fields).unwrap().retries(status), expected);
        }
    }
}
