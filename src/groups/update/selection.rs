use super::{Fields, take};
use crate::groups::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Models {
    enabled: bool,
    models: Option<Vec<String>>,
}
fn unique(items: Option<Vec<String>>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .unwrap_or_default()
        .into_iter()
        .filter_map(|s| {
            let s = s.trim();
            (!s.is_empty() && seen.insert(s.to_owned())).then(|| s.to_owned())
        })
        .collect()
}

pub(crate) fn scoped_models(source: &[u8]) -> Result<Value> {
    let field_error = || Error::BadUpdate("仅支持单独提交 models_list_config");
    let format_error = || Error::BadUpdate("模型展示配置格式无效");
    let mut outer: Fields = serde_json::from_slice(source).map_err(|_| field_error())?;
    if outer.len() != 1 {
        return Err(field_error());
    }
    let Some(Value::Object(cfg)) = outer.remove("models_list_config") else {
        return Err(format_error());
    };
    let mut enabled = false;
    let mut models = None;
    for (key, v) in cfg {
        match key.to_ascii_lowercase().as_str() {
            "enabled" => {
                if !v.is_null() {
                    enabled = v.as_bool().ok_or_else(format_error)?;
                }
            }
            "models" => {
                if !v.is_null() {
                    let arr = v.as_array().ok_or_else(format_error)?;
                    let ids = arr
                        .iter()
                        .map(|id| {
                            if id.is_null() {
                                Ok(String::new())
                            } else {
                                id.as_str().map(str::to_owned).ok_or_else(format_error)
                            }
                        })
                        .collect::<Result<Vec<_>>>()?;
                    if ids.len() > 1024 {
                        return Err(Error::Policy(
                            "SCOPED_GROUP_MODELS_INVALID",
                            "模型数量超过限制",
                        ));
                    }
                    if ids.iter().any(|s| s.trim().is_empty() || s.len() > 512) {
                        return Err(Error::Policy(
                            "SCOPED_GROUP_MODELS_INVALID",
                            "模型 ID 格式无效",
                        ));
                    }
                    models = Some(ids);
                }
            }
            _ => return Err(format_error()),
        }
    }
    let mut result = json!({"enabled":enabled});
    let ids = unique(models);
    if !ids.is_empty() {
        result["models"] = json!(ids);
    }
    Ok(result)
}

pub(super) fn merge(req: &mut Fields, cfg: &mut Value) -> Result<()> {
    if let Some(m) = take::<Models>(req, "models_list_config")? {
        cfg["models_list_config"] = json!({"enabled":m.enabled,"models":unique(m.models)});
    }
    if let Some(v) = take::<BTreeMap<String, Option<Vec<String>>>>(req, "model_routing")? {
        cfg["model_routing"] = json!(
            v.into_iter()
                .map(|(k, v)| (k, v.unwrap_or_default()))
                .collect::<BTreeMap<_, _>>()
        );
    }
    if let Some(v) = take::<bool>(req, "model_routing_enabled")? {
        cfg["model_routing_enabled"] = json!(v);
    }
    Ok(())
}
