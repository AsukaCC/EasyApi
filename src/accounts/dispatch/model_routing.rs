use super::Unavailable;
use serde_json::Value;
use sqlx::SqliteConnection;

fn preferred<'a>(config: &'a Value, model: &str) -> Option<&'a Value> {
    if model.is_empty() || config["model_routing_enabled"] != true {
        return None;
    }
    let rules = config["model_routing"].as_object()?;
    let nonempty = |value: &Value| value.as_array().is_some_and(|ids| !ids.is_empty());
    rules.get(model).filter(|ids| nonempty(ids)).or_else(|| {
        rules
            .iter()
            .filter(|(_, ids)| nonempty(ids))
            .filter_map(|(pattern, ids)| {
                let prefix = pattern.strip_suffix('*')?;
                model.starts_with(prefix).then_some((prefix.len(), ids))
            })
            .max_by_key(|(length, _)| *length)
            .map(|(_, ids)| ids)
    })
}

pub(super) async fn ids(
    db: &mut SqliteConnection,
    group: Option<&str>,
    model: &str,
) -> Result<Option<String>, Unavailable> {
    let Some(group) = group else { return Ok(None) };
    let raw: String = sqlx::query_scalar("SELECT admin_config FROM groups WHERE id=?")
        .bind(group)
        .fetch_one(&mut *db)
        .await
        .map_err(|_| Unavailable::Storage)?;
    let config = serde_json::from_str(&raw).map_err(|_| Unavailable::Storage)?;
    let Some(ids) = preferred(&config, model) else {
        return Ok(None);
    };
    let mut selected = serde_json::json!({"id":group,"model_routing":{model:ids}});
    crate::groups::routing_ids::resolve(db, std::slice::from_mut(&mut selected))
        .await
        .map_err(|_| Unavailable::Storage)?;
    Ok(Some(selected["model_routing"][model].to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nonempty_exact_then_prefix_rules_preserve_case_and_literal_characters() {
        let config = json!({"model_routing_enabled":true,"model_routing":{
            "Claude_%*":["prefix"],"Claude_%A":["exact"],"Claude_%B":[],
            "*":["default"]
        }});
        for (model, expected) in [
            ("Claude_%A", "exact"),
            ("Claude_%B", "prefix"),
            ("claude_%A", "default"),
            ("Claude-xA", "default"),
        ] {
            assert_eq!(preferred(&config, model), Some(&json!([expected])));
        }
        assert!(preferred(&config, "").is_none());
        let mut disabled = config;
        disabled["model_routing_enabled"] = false.into();
        assert!(preferred(&disabled, "Claude_%A").is_none());
    }
}
