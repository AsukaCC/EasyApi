//! Persist the Messages dispatch and service tier controls of a group.
use super::{BAD, Fields, Result, take};
use crate::accounts::model_names::compat_requested_model;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn merge(
    req: &mut Fields,
    platform: &str,
    config: &mut Value,
    operator: &mut Value,
) -> Result<()> {
    let openai = platform == "openai";
    for key in [
        "allow_messages_dispatch",
        "allow_live",
        "ccs_codex_ws_enabled",
    ] {
        let incoming = take::<bool>(req, key)?;
        if !openai {
            config[key] = json!(false);
        } else if let Some(value) = incoming {
            config[key] = json!(value);
        }
    }
    for key in [
        "force_openai_fast",
        "force_openai_ultrafast",
        "free_openai_fast",
    ] {
        let incoming = take::<bool>(req, key)?;
        if !matches!(platform, "openai") {
            operator[key] = json!(false);
        } else if let Some(value) = incoming {
            operator[key] = json!(value);
        }
    }
    let model = take::<String>(req, "default_mapped_model")?;
    let mapping = take::<Input>(req, "messages_dispatch_model_config")?;
    if openai {
        if let Some(value) = model {
            operator["default_mapped_model"] = json!(value);
        }
        if let Some(value) = mapping {
            operator["messages_dispatch_model_config"] = value.normalize()?;
        }
    } else {
        operator["default_mapped_model"] = json!("");
        operator["messages_dispatch_model_config"] = json!({});
    }
    Ok(())
}

#[derive(Deserialize)]
pub(super) struct Input {
    opus_mapped_model: Option<String>,
    sonnet_mapped_model: Option<String>,
    haiku_mapped_model: Option<String>,
    exact_model_mappings: Option<BTreeMap<String, Option<String>>>,
}

impl Input {
    pub(super) fn normalize(self) -> Result<Value> {
        let mut out = json!({});
        for (family, v) in [
            ("opus_mapped_model", self.opus_mapped_model),
            ("sonnet_mapped_model", self.sonnet_mapped_model),
            ("haiku_mapped_model", self.haiku_mapped_model),
        ] {
            let target = compat_requested_model(v.as_deref().unwrap_or_default());
            if !target.is_empty() {
                out[family] = json!(target);
            }
        }
        let mut exact = BTreeMap::new();
        for (key, raw) in self.exact_model_mappings.unwrap_or_default() {
            let key = key.trim();
            let target = compat_requested_model(raw.as_deref().unwrap_or_default());
            if !key.is_empty()
                && !target.is_empty()
                && exact
                    .insert(key.to_owned(), target.clone())
                    .is_some_and(|old| old != target)
            {
                return Err(BAD); // Go's map order cannot resolve conflicting trimmed keys deterministically.
            }
        }
        if !exact.is_empty() {
            out["exact_model_mappings"] = json!(exact);
        }
        Ok(out)
    }
}
