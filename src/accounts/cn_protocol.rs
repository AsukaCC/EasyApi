use super::dto::PrivateFields;
use serde_json::{Map, Value};

pub(super) fn editor_fields(platform: &str, kind: &str) -> &'static [&'static str] {
    match (platform, kind) {
        ("kimi" | "deepseek" | "minimax", "apikey") => &["account_mode", "api_protocol"],
        ("zhipu", "apikey") => &[
            "account_mode",
            "api_protocol",
            "zhipu_organization",
            "zhipu_project",
        ],
        _ => &[],
    }
}

pub(super) fn set_support(platform: &str, kind: &str, fields: &mut PrivateFields) {
    if editor_fields(platform, kind).is_empty() {
        return;
    }
    let supported = platform != "zhipu"
        && fields
            .credentials
            .get("api_protocol")
            .and_then(Value::as_str)
            .map(str::trim)
            == Some("responses");
    let extra = fields.extra.get_or_insert_with(Map::new);
    extra.insert(
        super::bulk_openai::MODE.into(),
        if supported { "force_responses" } else { "auto" }.into(),
    );
    extra.insert("openai_responses_supported".into(), supported.into());
}

pub(super) fn is_cn_provider(name: &str) -> bool {
    matches!(name, "kimi" | "zhipu" | "deepseek" | "minimax")
}

pub(crate) fn is_cn_or_opencode(platform: &str) -> bool {
    platform == "opencode_go" || is_cn_provider(platform)
}

pub(super) fn chat_route<'a>(
    platform: &str,
    credentials: &'a Map<String, Value>,
    extra: &Map<String, Value>,
) -> Option<(super::opencode::Protocol, &'a str)> {
    use super::opencode::Protocol;
    if !is_cn_provider(platform) {
        return None;
    }
    let setting = |key: &str| credentials.get(key).and_then(Value::as_str).map(str::trim);
    let protocol = match setting("api_protocol") {
        Some("anthropic") => Protocol::Messages,
        Some("responses") if platform != "zhipu" => Protocol::Responses,
        _ if super::responses_probe::uses_chat(Some(extra)) => Protocol::Chat,
        _ => Protocol::Responses,
    };
    if let Some(base) = setting("base_url").filter(|s| !s.is_empty()) {
        return Some((protocol, base));
    }
    let coding = setting("account_mode") == Some("coding");
    let base = match protocol {
        Protocol::Messages => messages_default(platform, coding)?,
        // The destination resolver supplies the original default DeepSeek origin.
        _ if platform == "deepseek" => "",
        _ => openai_default(platform, coding)?,
    };
    Some((protocol, base))
}

pub(super) fn messages_default(platform: &str, coding: bool) -> Option<&'static str> {
    Some(match platform {
        "kimi" if coding => "https://api.kimi.com/coding",
        "kimi" => "https://api.moonshot.cn/anthropic",
        "zhipu" => "https://open.bigmodel.cn/api/anthropic",
        "minimax" => "https://api.minimaxi.com/anthropic",
        "deepseek" => "https://api.deepseek.com/anthropic",
        _ => return None,
    })
}

pub(super) fn openai_default(platform: &str, coding: bool) -> Option<&'static str> {
    Some(match platform {
        "kimi" if coding => "https://api.kimi.com/coding/v1",
        "kimi" => "https://api.moonshot.cn/v1",
        "zhipu" if coding => "https://open.bigmodel.cn/api/coding/paas/v4",
        "zhipu" => "https://open.bigmodel.cn/api/paas/v4",
        "minimax" => "https://api.minimaxi.com/v1",
        "deepseek" => "https://api.deepseek.com",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::opencode::Protocol;
    use serde_json::json;

    #[test]
    fn provider_mode_and_protocol_choose_the_default_endpoint() {
        for (provider, mode, protocol, expected, base) in [
            (
                "kimi",
                "payg",
                "chat_completions",
                Protocol::Chat,
                "https://api.moonshot.cn/v1",
            ),
            (
                "kimi",
                "coding",
                "responses",
                Protocol::Responses,
                "https://api.kimi.com/coding/v1",
            ),
            (
                "kimi",
                "coding",
                "anthropic",
                Protocol::Messages,
                "https://api.kimi.com/coding",
            ),
            (
                "zhipu",
                "coding",
                "responses",
                Protocol::Chat,
                "https://open.bigmodel.cn/api/coding/paas/v4",
            ),
            (
                "zhipu",
                "payg",
                "anthropic",
                Protocol::Messages,
                "https://open.bigmodel.cn/api/anthropic",
            ),
            (
                "minimax",
                "coding",
                "anthropic",
                Protocol::Messages,
                "https://api.minimaxi.com/anthropic",
            ),
            (
                "minimax",
                "payg",
                "responses",
                Protocol::Responses,
                "https://api.minimaxi.com/v1",
            ),
        ] {
            let credentials = json!({"api_protocol":protocol,"account_mode":mode});
            let extra = json!({"openai_responses_supported":false});
            assert_eq!(
                chat_route(
                    provider,
                    credentials.as_object().unwrap(),
                    extra.as_object().unwrap()
                ),
                Some((expected, base))
            );
        }
    }
}
