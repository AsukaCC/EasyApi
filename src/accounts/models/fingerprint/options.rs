use super::*;
use crate::accounts::model_names::{self, family};

pub(in crate::accounts) fn text_model(id: &str) -> bool {
    let lower = id.to_lowercase();
    !id.trim().is_empty()
        && ![
            "image",
            "imagine",
            "video",
            "audio",
            "voice",
            "tts",
            "stt",
            "whisper",
            "realtime",
            "embedding",
            "rerank",
            "moderation",
            "dall-e",
            "sora",
            "veo",
            "imagen",
        ]
        .iter()
        .any(|word| lower.contains(word))
}

pub(super) fn validate_request(
    model: &str,
    protocol: &str,
    native: bool,
) -> crate::accounts::Result<()> {
    let bad = |code, msg| Error::ProxyFailure(StatusCode::BAD_REQUEST, code, msg);
    if model.len() > 100 || model.contains(['\r', '\n', '*']) || !text_model(model) {
        return Err(bad("INVALID_MODEL", "Select an upstream text model"));
    }
    if super::super::retired(model) {
        return Err(bad(
            "MODEL_RETIRED",
            "GPT-5.4 and GPT-5.5 model families have been retired",
        ));
    }
    if native && !matches!(protocol, "" | "auto" | "native") {
        return Err(bad(
            "INVALID_PROTOCOL",
            "This account tests through its native protocol; select automatic detection",
        ));
    }
    if !native && !matches!(protocol, "" | "auto" | "chat" | "anthropic") {
        return Err(bad("INVALID_PROTOCOL", "Invalid test protocol"));
    }
    Ok(())
}

fn defaults(id: &str) -> &'static [&'static str] {
    if id.starts_with("claude-") {
        let lower = id.to_lowercase();
        return model_names::claude_levels(crate::accounts::claude_effort_id(&lower));
    }
    if ["gpt-5", "gpt-6", "o1", "o3", "o4"]
        .iter()
        .any(|prefix| id.starts_with(prefix))
    {
        let normalized = model_names::catalog_name(id);
        if model_names::gpt62_or_63_profile(id).is_some() {
            return &["low", "medium", "high", "xhigh", "max"];
        }
        match model_names::gpt61_profile(id) {
            Some("gpt-6.1-terra") => return &["none", "low", "medium", "high", "xhigh", "max"],
            Some("gpt-6.1-sol") => return &["low", "medium", "high", "xhigh", "max", "ultra"],
            _ => (),
        }
        if family(&normalized, "gpt-6-sol") || family(&normalized, "gpt-6-luna") {
            return &["none", "low", "medium", "high", "xhigh", "max"];
        }
        if matches!(
            id.trim().to_ascii_lowercase().as_str(),
            "gpt-5.6-sol" | "gpt-5.6-terra"
        ) {
            return &["low", "medium", "high", "xhigh", "max", "ultra"];
        }
        if model_names::astra(id)
            || model_names::spelling(&normalized, "gpt-5.6", model_names::date_spelling)
            || ["gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna"]
                .iter()
                .any(|s| family(&normalized, s))
        {
            return &["low", "medium", "high", "xhigh", "max"];
        }
        return &["low", "medium", "high", "xhigh"];
    }
    let lower = id.trim().to_ascii_lowercase();
    let grok = ["xai/", "x-ai/", "grok/"]
        .iter()
        .find_map(|p| lower.strip_prefix(p))
        .unwrap_or(&lower);
    if model_names::grok_efforts(grok) {
        return &["low", "high"];
    }
    &[]
}

fn levels(meta: &Value) -> Option<Vec<&str>> {
    meta["supported_reasoning_levels"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()
        .filter(|v| !v.is_empty())
}

pub(super) fn models(catalog: &Value, private: &PrivateFields) -> Value {
    let prior = private
        .extra
        .as_ref()
        .and_then(|m| m.get("upstream_model_metadata"));
    let ids: BTreeSet<_> = catalog["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|id| text_model(id) && !super::super::retired(id))
        .collect();
    Value::Array(
        ids.into_iter()
            .map(|id| {
                let meta = &catalog["metadata"][id];
                let name = meta["display_name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(id);
                let mut available = levels(meta);
                if available.is_none() && meta["reasoning"] != false {
                    available = prior.and_then(|p| levels(&p["models"][id]));
                    if available.is_none() {
                        let fallback = defaults(id);
                        if !fallback.is_empty() {
                            available = Some(fallback.to_vec())
                        }
                    }
                }
                json!({"id":id,"display_name":name,"reasoning_levels":available})
            })
            .collect(),
    )
}
