use super::diagnostic;
use crate::monitor_sample;
use anyhow::{Context, Result};
use serde_json::{Map, Value, json};

fn safe_path(raw: &str) -> String {
    let path = raw.split(['?', '#']).next().unwrap_or("");
    if path.is_empty() {
        return String::new();
    }
    if !path.starts_with('/') || path.starts_with("//") {
        return "[redacted]".into();
    }
    path.split('/')
        .map(|part| {
            if super::is_public_model(part) || uuid::Uuid::parse_str(part).is_ok() {
                part.into()
            } else {
                monitor_sample(part)
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn event(value: &mut Value) -> Result<()> {
    let fields = value
        .as_object_mut()
        .context("invalid archived upstream event")?;
    fields.retain(|k, v| match k.as_str() {
        "at_unix_ms" | "upstream_status_code" | "dropped_earlier_attempts" => v.is_i64(),
        "passthrough" => v.is_boolean(),
        "account_id" | "proxy_id" => v
            .as_str()
            .is_some_and(|s| uuid::Uuid::parse_str(s.trim()).is_ok()),
        "model"
        | "account_name"
        | "proxy_name"
        | "platform"
        | "stage"
        | "scope"
        | "reason"
        | "kind"
        | "message"
        | "detail"
        | "upstream_request_id"
        | "upstream_response_body"
        | "upstream_url" => v.is_string(),
        _ => false,
    });
    for (key, value) in fields.iter_mut() {
        let Value::String(s) = value else { continue };
        *s = match key.as_str() {
            "account_id" | "proxy_id" => s.trim().to_owned(),
            "upstream_request_id" => super::field("request_id", s),
            "detail" | "upstream_response_body" => diagnostic(s),
            "upstream_url" if s.is_empty() => String::new(),
            "upstream_url" => reqwest::Url::parse(s)
                .ok()
                .filter(|u| matches!(u.scheme(), "http" | "https"))
                .map(|u| {
                    format!(
                        "{}{}",
                        u.origin().ascii_serialization(),
                        safe_path(u.path())
                    )
                })
                .unwrap_or_else(|| "[redacted]".into()),
            _ => monitor_sample(s),
        };
    }
    if fields.contains_key("proxy_id") {
        if fields
            .get("proxy_name")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            fields.insert("proxy_name".into(), json!("proxy"));
        }
    } else {
        fields.insert("proxy_id".into(), Value::Null);
        if fields.get("proxy_name") != Some(&json!("direct/no_proxy")) {
            fields.insert("proxy_name".into(), json!("unknown"));
        }
    }
    Ok(())
}

/// The caller selects fixed source columns. Only displayable diagnostics enter staging.
pub fn project_error_detail(obj: &mut Map<String, Value>) -> Result<()> {
    for key in [
        "phase",
        "type",
        "severity",
        "error_owner",
        "error_source",
        "platform",
        "message",
        "user_agent",
        "error_body",
        "upstream_error_message",
        "upstream_error_detail",
        "request_path",
        "inbound_endpoint",
        "upstream_endpoint",
    ] {
        if let Some(Value::String(s)) = obj.get_mut(key) {
            *s = match key {
                "request_path" | "inbound_endpoint" | "upstream_endpoint" => safe_path(s),
                "error_body" | "upstream_error_detail" => diagnostic(s),
                _ => monitor_sample(s),
            };
        }
    }
    if let Some(value) = obj.remove("upstream_errors")
        && !value.is_null()
    {
        let mut events = value
            .as_array()
            .context("invalid archived upstream events")?
            .clone();
        for item in &mut events {
            event(item)?;
        }
        obj.insert(
            "upstream_errors".into(),
            json!(serde_json::to_string(&events)?),
        );
    }
    for key in [
        "upstream_status_code",
        "upstream_error_message",
        "upstream_error_detail",
        "api_key_prefix",
    ] {
        if obj
            .get(key)
            .is_some_and(|v| v.is_null() || v.as_str() == Some(""))
        {
            obj.remove(key);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_limits_nested_diagnostics_and_normalizes_proxy_attribution() -> Result<()> {
        let mut data = json!({"request_path":"/v1/messages?trace=synthetic","upstream_errors":[
            {"message":"Unavailable","stage":"inference","upstream_response_body":r#"{"error":{"message":"busy","headers":"synthetic"}}"#,
             "proxy_name":"stale","upstream_url":"https://example.invalid/v1/chat?trace=synthetic","unknown":"synthetic"},
            {"proxy_name":"direct/no_proxy"}],"upstream_status_code":null});
        project_error_detail(data.as_object_mut().unwrap())?;
        assert_eq!(data["request_path"], "/v1/messages");
        let attempts: Value = serde_json::from_str(data["upstream_errors"].as_str().unwrap())?;
        assert_eq!(
            attempts[0]["upstream_url"],
            "https://example.invalid/v1/chat"
        );
        assert_eq!(attempts[0]["proxy_name"], "unknown");
        assert!(attempts[0]["proxy_id"].is_null());
        assert_eq!(attempts[1]["proxy_name"], "direct/no_proxy");
        assert!(attempts[0].get("unknown").is_none());
        assert!(
            !attempts[0]["upstream_response_body"]
                .as_str()
                .unwrap()
                .contains("headers")
        );
        assert!(data.get("upstream_status_code").is_none());
        Ok(())
    }
}
