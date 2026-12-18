pub(crate) fn outbound_model<'a>(platform: &str, model: &'a str) -> &'a str {
    if platform != "deepseek" {
        return model;
    }
    without_long_context_suffix(model.trim())
}

pub(crate) fn without_long_context_suffix(mut name: &str) -> &str {
    while name.len() > 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b"[1m]") {
        name = &name[..name.len() - 4];
    }
    name
}

pub(super) fn deepseek_servable(raw: &str) -> bool {
    matches!(
        outbound_model("deepseek", raw)
            .to_ascii_lowercase()
            .as_str(),
        "deepseek-flash"
            | "deepseek-v4-pro"
            | "deepseek-v4-flash"
            | "deepseek-v4-flash-vision-exp"
            | "deepseek-v4-pro-0813"
    )
}

pub(crate) fn supports_verbosity(raw: &str) -> bool {
    let Some(version) = raw.strip_prefix("gpt-") else {
        return true;
    };
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let (major, rest) = version.split_at(digits(version));
    match major.parse::<u64>() {
        Ok(5) => rest
            .strip_prefix('.')
            .and_then(|s| s[..digits(s)].parse::<u64>().ok())
            .is_none_or(|minor| minor >= 3),
        Ok(n) => n > 5,
        Err(_) => false,
    }
}

/// Only foundation models and AWS-managed inference profiles name their model
/// in the ARN. Application profiles and provisioned resources have opaque IDs.
fn bedrock_arn_model(arn: &str) -> Option<&str> {
    let mut parts = arn.strip_prefix("arn:")?.splitn(5, ':');
    let partition = parts.next()?;
    let service = parts.next()?;
    let region = parts.next()?;
    let account = parts.next()?;
    let (kind, model) = parts.next()?.split_once('/')?;
    if !matches!(partition, "aws" | "aws-us-gov" | "aws-cn")
        || service != "bedrock"
        || region.is_empty()
        || !region
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || model.contains('/')
    {
        return None;
    }
    match kind {
        "foundation-model" if account.is_empty() => Some(model),
        "inference-profile"
            if account.len() == 12 && account.bytes().all(|b| b.is_ascii_digit()) =>
        {
            Some(model)
        }
        _ => None,
    }
}

pub(crate) fn bedrock_claude_id(model: &str) -> Option<&str> {
    let model = if model.starts_with("arn:") {
        bedrock_arn_model(model)?
    } else {
        model
    };
    let id = model
        .split_once('.')
        .filter(|(prefix, _)| {
            matches!(
                *prefix,
                "us" | "eu" | "apac" | "jp" | "au" | "us-gov" | "global"
            )
        })
        .map_or(model, |(_, id)| id);
    id.strip_prefix("anthropic.")
        .filter(|id| id.starts_with("claude-"))
}

pub(crate) fn without_bedrock_revision(id: &str) -> &str {
    id.strip_suffix("-v1:0")
        .or_else(|| id.strip_suffix("-v1"))
        .unwrap_or(id)
}

/// The Vertex URL identifies a Claude revision with an at-sign before the date.
pub(crate) fn vertex_claude_revision(name: &str) -> Option<String> {
    let (family, date) = name.split_once('@')?;
    (family.starts_with("claude-") && date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("{family}-{date}"))
}

pub(crate) fn valid_date(s: &str) -> bool {
    date_spelling(s) && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

pub(crate) fn date_spelling(s: &str) -> bool {
    s.len() == 10
        && s.bytes().enumerate().all(|(n, b)| {
            if n == 4 || n == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

pub(crate) fn effort(s: &str) -> bool {
    matches!(s, "none" | "minimal" | "low" | "medium" | "high" | "xhigh")
}

pub(crate) fn spelling(id: &str, base: &str, extra: impl Fn(&str) -> bool) -> bool {
    id == base
        || id
            .strip_prefix(base)
            .and_then(|s| s.strip_prefix('-'))
            .is_some_and(|s| effort(s) || matches!(s, "max" | "openai-compact") || extra(s))
}

/// The two official descriptors accept different separators and suffixes.
pub(crate) fn gpt61_profile(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().rsplit('/').next()?.to_ascii_lowercase();
    let terra = lower
        .replace('_', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .replace("gpt61", "gpt-6.1")
        .replace("gpt6.1", "gpt-6.1");
    if spelling(&terra, "gpt-6.1-terra", |_| false) {
        return Some("gpt-6.1-terra");
    }
    let sol = lower
        .replace("gpt61", "gpt-6.1")
        .replace("gpt6.1", "gpt-6.1")
        .replace("gpt 6.1", "gpt-6.1");
    spelling(&sol, "gpt-6.1-sol", |s| s == "ultra" || valid_date(s)).then_some("gpt-6.1-sol")
}

pub(crate) fn gpt62_or_63_profile(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().rsplit('/').next()?.to_ascii_lowercase();
    let dashed = lower
        .replace('_', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .replace("gpt63", "gpt-6.3")
        .replace("gpt6.3", "gpt-6.3")
        .replace("gpt62", "gpt-6.2")
        .replace("gpt6.2", "gpt-6.2");
    ["gpt-6.3-astra", "gpt-6.2-astra", "gpt-6.2-sol"]
        .into_iter()
        .find(|base| spelling(&dashed, base, valid_date))
}

pub(crate) fn astra63(raw: &str) -> bool {
    gpt62_or_63_profile(raw) == Some("gpt-6.3-astra")
}

pub(crate) fn codex_forward_model(raw: &str) -> String {
    let name = catalog_name(raw);
    if astra63(&name) && name.strip_prefix("gpt-6.3-astra-").is_some_and(valid_date) {
        return name;
    }
    codex_model(raw).to_owned()
}

/// Service-level alias spelling used by the pinned gateway's model catalog.
pub(crate) fn catalog_name(raw: &str) -> String {
    let segment = raw
        .rsplit('/')
        .next()
        .unwrap_or(raw)
        .trim()
        .to_ascii_lowercase();
    let mut name = segment
        .replace('_', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    while name.contains("--") {
        name = name.replace("--", "-");
    }
    for (prefix, expanded) in [
        ("gpt5", "gpt-5"),
        ("gpt63", "gpt-6.3"),
        ("gpt62", "gpt-6.2"),
        ("gpt61", "gpt-6.1"),
        ("gpt6", "gpt-6"),
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            name = format!("{expanded}{rest}");
            break;
        }
    }
    name.replace("gpt-5.4mini", "gpt-5.4-mini")
        .replace("gpt-5.4nano", "gpt-5.4-nano")
        .replace("gpt-5.3-codexspark", "gpt-5.3-codex-spark")
        .replace("gpt-5.3codexspark", "gpt-5.3-codex-spark")
        .replace("gpt-5.3codex", "gpt-5.3-codex")
}

pub(crate) fn family(name: &str, base: &str) -> bool {
    name == base
        || name
            .strip_prefix(base)
            .is_some_and(|tail| tail.starts_with('-'))
}

pub(crate) fn astra(raw: &str) -> bool {
    let name = catalog_name(raw);
    name == "gpt-6" || family(&name, "gpt-6-astra")
}

pub(crate) fn gpt6_model(raw: &str) -> bool {
    let name = catalog_name(raw);
    name == "gpt-6"
        || ["gpt-6-astra", "gpt-6-sol", "gpt-6-luna"]
            .iter()
            .any(|base| family(&name, base))
        || gpt61_profile(raw).is_some()
        || gpt62_or_63_profile(raw).is_some()
}

pub(super) fn oauth_servable(public: &str) -> bool {
    let name = public
        .rsplit('/')
        .next()
        .unwrap_or(public)
        .trim()
        .to_ascii_lowercase();
    !matches!(
        name.as_str(),
        "k3" | "k3-256k" | "k3.1-pro" | "k3.1-pro-highspeed"
    ) && ![
        "deepseek-",
        "glm-",
        "kimi-",
        "moonshot-",
        "qwen-",
        "qwen2-",
        "qwen3-",
        "qwen4-",
        "qwq-",
        "minimax-",
        "gemini-",
        "gemma-",
        "grok-",
        "doubao-",
        "hunyuan-",
        "llama-",
        "llama2-",
        "llama3-",
        "meta-llama",
        "mistral-",
        "mixtral-",
        "baichuan-",
        "ernie-",
        "step-",
        "seed-",
        "yi-",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

/// Match the pinned Codex HTTP service's text model aliases after account mapping.
pub(crate) fn codex_model(raw: &str) -> &str {
    let raw = raw.trim();
    if super::dispatch::retired(raw) || raw.to_ascii_lowercase().starts_with("gpt-image-") {
        return raw;
    }
    let name = catalog_name(raw);
    if let Some(profile) = gpt62_or_63_profile(&name).or_else(|| gpt61_profile(&name)) {
        return profile;
    }
    match name.as_str() {
        "codex-auto-review" => return "codex-auto-review",
        "gpt-5" => return "gpt-5",
        "gpt-5-mini" => return "gpt-5-mini",
        "gpt-5-nano" => return "gpt-5-nano",
        "gpt-5.1" => return "gpt-5.1",
        _ => (),
    }
    for base in ["gpt-6-sol", "gpt-6-luna"] {
        if family(&name, base) {
            return base;
        }
    }
    if astra(&name) {
        return "gpt-6-astra";
    }
    for base in ["gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna"] {
        if name.contains(base) {
            return base;
        }
    }
    if name == "gpt-5.6"
        || name
            .strip_prefix("gpt-5.6-")
            .is_some_and(|s| s == "max" || effort(s) || date_spelling(s))
    {
        return "gpt-5.6-sol";
    }
    if name.starts_with("gpt-5.6-") {
        return raw;
    }
    if (name.starts_with("gpt-") || name.contains("codex")) && name.contains("gpt-5.2") {
        return "gpt-5.2";
    }
    if name.contains("gpt-5.3-codex-spark") {
        return "gpt-5.3-codex-spark";
    }
    if name.contains("codex") || name.starts_with("gpt-") && name.contains("gpt-5.3") {
        return "gpt-5.3-codex";
    }
    raw
}

// Mirrors NormalizeOpenAICompatRequestedModel: only recognized 6.x spellings or a GPT
// effort suffix enter normalization; other provider prefixes and original case survive.
pub(crate) fn compat_requested_model(raw: &str) -> String {
    let full = raw.trim();
    let last = full.rsplit('/').next().unwrap_or_default();
    let lower = last.to_ascii_lowercase();
    let dashed = lower
        .replace('_', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    if gpt62_or_63_profile(full).is_some() {
        return codex_forward_model(full);
    }
    if let Some(profile) = gpt61_profile(full) {
        return profile.into();
    }
    let segment = last.trim();
    let s = lower.trim();
    let tail = s
        .rsplit(['-', '_', ' '])
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    if !s.starts_with("gpt-") || !(effort(tail) || tail == "extrahigh") {
        return full.into();
    }
    if crate::accounts::dispatch::retired(segment) || s.starts_with("gpt-image-") {
        return segment.into();
    }
    let id = dashed
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .replace("gpt-5.3codex", "gpt-5.3-codex")
        .replace("gpt-5.3-codexspark", "gpt-5.3-codex-spark");
    for base in [
        "gpt-6.3-astra",
        "gpt-6.2-astra",
        "gpt-6.2-sol",
        "gpt-6.1-terra",
        "gpt-6.1-sol",
    ] {
        if spelling(&id, base, |_| false) {
            return base.into();
        }
    }
    for base in ["gpt-6-sol", "gpt-6-luna", "gpt-6-astra"] {
        if id.strip_prefix(base).is_some_and(|s| s.starts_with('-')) {
            return base.into();
        }
    }
    for base in ["gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna"] {
        if id.contains(base) {
            return base.into();
        }
    }
    if id.strip_prefix("gpt-5.6-").is_some_and(effort) {
        return "gpt-5.6-sol".into();
    }
    if id.starts_with("gpt-5.6-") {
        return segment.into();
    }
    for (alias, base) in [
        ("gpt-5.2", "gpt-5.2"),
        ("gpt-5.3-codex-spark", "gpt-5.3-codex-spark"),
        ("gpt-5.3", "gpt-5.3-codex"),
        ("codex", "gpt-5.3-codex"),
    ] {
        if id.contains(alias) {
            return base.into();
        }
    }
    segment.into()
}

#[cfg(test)]
mod codex_tests {
    use super::*;
    #[test]
    fn aliases_only_apply_to_known_codex_names() {
        for (raw, expected) in [
            ("vendor/GPT5.3_CodexSpark-high", "gpt-5.3-codex-spark"),
            ("gpt-5.1-codex", "gpt-5.3-codex"),
            ("gpt-5.2-codex", "gpt-5.2"),
            ("gpt-6", "gpt-6-astra"),
            ("codex-auto-review", "codex-auto-review"),
            ("vendor/gpt61-terra-high", "gpt-6.1-terra"),
            ("gpt-5.6-unknown", "gpt-5.6-unknown"),
            ("gpt-4.1-nano", "gpt-4.1-nano"),
        ] {
            assert_eq!(codex_model(raw), expected);
        }
        assert!(!oauth_servable("vendor/k3") && oauth_servable("k3-private"));
    }
}

pub(crate) fn claude_levels(id: &str) -> &'static [&'static str] {
    let family =
        |base: &str| id == base || id.strip_prefix(base).is_some_and(|s| s.starts_with('-'));
    if [
        "claude-mythos-5",
        "claude-fable-5",
        "claude-sonnet-5",
        "claude-opus-4-8",
        "claude-opus-4-7",
        "claude-opus-5",
        "claude-haiku-5-5",
    ]
    .into_iter()
    .any(family)
    {
        &["low", "medium", "high", "xhigh", "max"]
    } else if [
        "claude-mythos-preview",
        "claude-sonnet-4-6",
        "claude-opus-4-6",
    ]
    .into_iter()
    .any(family)
    {
        &["low", "medium", "high", "max"]
    } else if family("claude-opus-4-5") {
        &["low", "medium", "high"]
    } else {
        &[]
    }
}

pub(crate) fn grok_efforts(model: &str) -> bool {
    matches!(
        model,
        "grok-4.5"
            | "grok-4.5-latest"
            | "grok-4.6"
            | "grok-4.6-latest"
            | "grok-4.3"
            | "grok-4.3-latest"
            | "grok-3-mini"
            | "grok-3-mini-fast"
            | "grok-4.20-0309-reasoning"
            | "grok-4.20-reasoning"
            | "grok-4.20-multi-agent-0309"
    )
}
