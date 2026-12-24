// Adapted from Codex Proxy RS 63955e6d (Apache-2.0), modified for EasyApi.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    /// 输入 token 数
    pub input_tokens: u64,
    /// 输出 token 数
    pub output_tokens: u64,
    /// 命中缓存的输入 token 数
    pub cached_input_tokens: u64,
    /// 写入 prompt cache 的输入 token 数
    pub cache_write_input_tokens: u64,
    /// 输出 token 中的 reasoning token 数
    pub reasoning_output_tokens: u64,
    /// 图片工具输入 token 数
    pub image_input_tokens: u64,
    /// 图片工具输出 token 数
    pub image_output_tokens: u64,
    /// 主模型总 token 数，不包含图片工具 token
    pub total_tokens: u64,
}

/// 从单个 JSON 响应体中提取用量
///
/// 该函数同时支持 Codex usage 结构和 OpenAI usage 结构
pub fn extract_usage(body: &Value) -> Option<TokenUsage> {
    let usage = body.get("usage").unwrap_or(body);
    if !usage.is_object() {
        return None;
    }

    let input_tokens = number_field(usage, "input_tokens")
        .or_else(|| number_field(usage, "prompt_tokens"))
        .unwrap_or_default();
    let output_tokens = number_field(usage, "output_tokens")
        .or_else(|| number_field(usage, "completion_tokens"))
        .unwrap_or_default();
    let cached_input_tokens =
        nested_number_field(usage, &["input_tokens_details", "cached_tokens"])
            .or_else(|| nested_number_field(usage, &["prompt_tokens_details", "cached_tokens"]))
            .or_else(|| number_field(usage, "cached_tokens"))
            .unwrap_or_default();
    let cache_write_input_tokens =
        nested_number_field(usage, &["input_tokens_details", "cache_write_tokens"])
            .or_else(|| {
                nested_number_field(usage, &["prompt_tokens_details", "cache_write_tokens"])
            })
            .or_else(|| number_field(usage, "cache_write_tokens"))
            .unwrap_or_default();
    let reasoning_output_tokens =
        nested_number_field(usage, &["output_tokens_details", "reasoning_tokens"])
            .or_else(|| {
                nested_number_field(usage, &["completion_tokens_details", "reasoning_tokens"])
            })
            .or_else(|| number_field(usage, "reasoning_tokens"))
            .unwrap_or_default();
    let image_input_tokens =
        nested_number_field(body, &["tool_usage", "image_gen", "input_tokens"]).unwrap_or_default();
    let image_output_tokens =
        nested_number_field(body, &["tool_usage", "image_gen", "output_tokens"])
            .unwrap_or_default();
    let total_tokens = number_field(usage, "total_tokens")
        .unwrap_or_else(|| input_tokens.saturating_add(output_tokens));

    let has_usage = [
        "input_tokens",
        "output_tokens",
        "prompt_tokens",
        "completion_tokens",
        "cached_tokens",
        "cache_write_tokens",
        "reasoning_tokens",
        "total_tokens",
    ]
    .iter()
    .any(|field| usage.get(*field).is_some())
        || usage.get("input_tokens_details").is_some()
        || usage.get("prompt_tokens_details").is_some()
        || usage.get("output_tokens_details").is_some()
        || usage.get("completion_tokens_details").is_some()
        || image_input_tokens > 0
        || image_output_tokens > 0;

    has_usage.then_some(TokenUsage {
        input_tokens,
        output_tokens,
        cached_input_tokens,
        cache_write_input_tokens,
        reasoning_output_tokens,
        image_input_tokens,
        image_output_tokens,
        total_tokens,
    })
}

/// 校验计价所需的 token 字段，拒绝缺失、非法、溢出或不一致的数值
///
/// 用量提取允许缺失字段补零；计价必须额外确认这些零值有明确的上游事实
#[must_use]
pub fn billable_usage_is_complete(response: &Value, usage: TokenUsage) -> bool {
    let Some(raw) = response.get("usage").filter(|value| value.is_object()) else {
        return false;
    };
    counters_complete(raw, usage)
}

pub(super) fn counters_complete(raw: &Value, usage: TokenUsage) -> bool {
    let input = raw
        .get("input_tokens")
        .or_else(|| raw.get("prompt_tokens"))
        .and_then(Value::as_u64);
    let output = raw
        .get("output_tokens")
        .or_else(|| raw.get("completion_tokens"))
        .and_then(Value::as_u64);
    let cached = raw
        .pointer("/input_tokens_details/cached_tokens")
        .or_else(|| raw.pointer("/prompt_tokens_details/cached_tokens"))
        .or_else(|| raw.get("cached_tokens"));
    let cached = match cached {
        Some(value) => value.as_u64(),
        None => Some(0),
    };
    let written = raw
        .pointer("/input_tokens_details/cache_write_tokens")
        .or_else(|| raw.pointer("/prompt_tokens_details/cache_write_tokens"))
        .or_else(|| raw.get("cache_write_tokens"));
    let written = match written {
        Some(value) => value.as_u64(),
        None => Some(0),
    };
    let total = usage.input_tokens.checked_add(usage.output_tokens);

    input == Some(usage.input_tokens)
        && output == Some(usage.output_tokens)
        && cached == Some(usage.cached_input_tokens)
        && written == Some(usage.cache_write_input_tokens)
        && usage
            .cached_input_tokens
            .checked_add(usage.cache_write_input_tokens)
            .is_some_and(|cached| cached <= usage.input_tokens)
        && total == Some(usage.total_tokens)
        && raw
            .get("total_tokens")
            .is_none_or(|value| value.as_u64() == total)
}

fn number_field(value: &Value, field: &str) -> Option<u64> {
    value.get(field)?.as_u64()
}

fn nested_number_field(value: &Value, path: &[&str]) -> Option<u64> {
    let mut current = value;
    for segment in path {
        current = current.get(*segment)?;
    }
    current.as_u64()
}
