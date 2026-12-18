use super::{Fields, take};
use crate::groups::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, HashSet};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Models {
    enabled: bool,
    models: Option<Vec<String>>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Manifest {
    enabled: bool,
    account_ids: Option<Vec<String>>,
    fallback_to_scheduler: bool,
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

pub(super) async fn merge(
    db: &mut SqliteConnection,
    id: &str,
    platform: &str,
    req: &mut Fields,
    cfg: &mut Value,
) -> Result<()> {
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
    let input = take::<Manifest>(req, "codex_models_manifest_config")?;
    if platform != "openai" {
        cfg["codex_models_manifest_config"] = json!({"enabled":false});
    } else if let Some(m) = input {
        let ids = unique(m.account_ids);
        if m.enabled {
            let fail = |msg| Error::Policy("INVALID_CODEX_MODELS_MANIFEST_CONFIG", msg);
            if ids.is_empty() || ids.len() > 10 {
                return Err(fail(
                    "codex models manifest config requires 1 to 10 accounts",
                ));
            }
            let members:i64=sqlx::query_scalar("SELECT count(*) FROM json_each(?) j JOIN upstream_account_groups b ON b.account_id=j.value AND b.group_id=? JOIN upstream_accounts a ON a.id=b.account_id AND a.platform='openai' AND a.deleted_at IS NULL JOIN upstream_account_data d ON d.account_id=a.id AND d.status='active'").bind(serde_json::to_string(&ids)?).bind(id).fetch_one(db).await?;
            if members != ids.len() as i64 {
                return Err(fail(
                    "codex models manifest config contains accounts not in this group or not active openai accounts",
                ));
            }
        }
        cfg["codex_models_manifest_config"] = json!({"enabled":m.enabled,"account_ids":ids,"fallback_to_scheduler":m.fallback_to_scheduler});
    }
    Ok(())
}
