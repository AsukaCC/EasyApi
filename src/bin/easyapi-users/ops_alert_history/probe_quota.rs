use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value};

#[derive(Clone, Copy)]
enum Shape {
    Snapshot,
    Tier,
    Balance,
}

fn project_object(map: &mut Map<String, Value>, shape: Shape) -> Result<()> {
    map.retain(|key, _| match shape {
        Shape::Snapshot => matches!(
            key.as_str(),
            "source"
                | "success"
                | "tiers"
                | "balance"
                | "balances"
                | "currency"
                | "plan_level"
                | "credential_invalid"
                | "error"
                | "fetched_at"
        ),
        Shape::Tier => matches!(
            key.as_str(),
            "window" | "label" | "used_percent" | "used" | "limit" | "reset_at"
        ),
        Shape::Balance => matches!(key.as_str(), "currency" | "balance"),
    });
    for (key, value) in map {
        if value.is_null() {
            continue;
        }
        match key.as_str() {
            "tiers" | "balances" => {
                let element = if key == "tiers" {
                    Shape::Tier
                } else {
                    Shape::Balance
                };
                for item in value.as_array_mut().context("invalid probe quota list")? {
                    project_object(
                        item.as_object_mut().context("invalid probe quota entry")?,
                        element,
                    )?;
                }
            }
            "balance" | "used_percent" | "used" | "limit" => {
                ensure!(value.is_number(), "invalid probe quota amount")
            }
            "success" | "credential_invalid" => {
                ensure!(value.is_boolean(), "invalid probe quota flag")
            }
            _ => {
                let Value::String(s) = value else {
                    anyhow::bail!("invalid probe quota text");
                };
                if matches!(key.as_str(), "fetched_at" | "reset_at")
                    && chrono::DateTime::parse_from_rfc3339(s).is_ok()
                {
                    continue;
                }
                *s = easyapi::monitor_sample(s);
            }
        }
    }
    Ok(())
}

pub(super) fn project(raw: &str) -> Result<String> {
    let mut value: Value = serde_json::from_str(raw).context("invalid monitor quota JSON")?;
    if !value.is_null() {
        project_object(
            value
                .as_object_mut()
                .context("invalid monitor quota snapshot")?,
            Shape::Snapshot,
        )?;
    }
    Ok(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn historical_quota_keeps_precision_and_time() -> Result<()> {
        let source = r#"{"tiers":[{"used":0.1234567890123456789,"reset_at":"2026-01-02T03:04:05Z"}],"balances":null,"error":"https://synthetic.invalid","unknown":"omit"}"#;
        let projected: Value = serde_json::from_str(&project(source)?)?;
        assert_eq!(
            projected["tiers"][0]["used"].to_string(),
            "0.1234567890123456789"
        );
        assert_eq!(projected["tiers"][0]["reset_at"], "2026-01-02T03:04:05Z");
        assert!(projected["balances"].is_null());
        assert!(projected.get("unknown").is_none());
        assert_eq!(projected["error"], "[redacted]");
        assert_eq!(project("null")?, "null");
        assert!(project(r#"{"tiers":{}}"#).is_err());
        Ok(())
    }
}
