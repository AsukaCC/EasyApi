use super::Store;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize)]
struct Config {
    name: String,
    enabled: bool,
    priority: i64,
    error_codes: Vec<i64>,
    keywords: Vec<String>,
    match_mode: String,
    platforms: Vec<String>,
    passthrough_code: bool,
    response_code: Option<i64>,
    passthrough_body: bool,
    custom_message: Option<String>,
    skip_monitoring: bool,
    description: Option<String>,
}
impl Store {
    pub fn legacy_error_rule_config(mut value: Value) -> anyhow::Result<Value> {
        for field in ["error_codes", "keywords", "platforms"] {
            if value.get(field) == Some(&Value::Null) {
                value[field] = json!([]);
            }
        }
        let config: Config = serde_json::from_value(value.clone())
            .map_err(|_| anyhow::anyhow!("invalid legacy error rule field type"))?;
        config
            .validate()
            .map_err(|_| anyhow::anyhow!("invalid legacy error rule configuration"))?;
        anyhow::ensure!(
            serde_json::to_value(config)? == value,
            "unsupported legacy error rule fields"
        );
        Ok(value)
    }
}
impl Config {
    fn validate(&self) -> anyhow::Result<()> {
        let msg = if self.name.is_empty() {
            "name: name is required"
        } else if !matches!(self.match_mode.as_str(), "any" | "all") {
            "match_mode: match_mode must be 'any' or 'all'"
        } else if self.error_codes.is_empty() && self.keywords.is_empty() {
            "conditions: at least one error_code or keyword is required"
        } else if !self.passthrough_code && self.response_code.unwrap_or(0) <= 0 {
            "response_code: response_code is required when passthrough_code is false"
        } else if !self.passthrough_body && self.custom_message.as_deref().unwrap_or("").is_empty()
        {
            "custom_message: custom_message is required when passthrough_body is false"
        } else {
            return Ok(());
        };
        anyhow::bail!(msg)
    }
}
