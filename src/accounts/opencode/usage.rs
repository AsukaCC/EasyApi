use super::super::{crypto, dto::Object};
use crate::auth::keys::Keys;
use serde_json::Value;

pub(in crate::accounts) const AUTO: &str = "opencode_go_usage_auto_refresh";
pub(in crate::accounts) const SNAPSHOT: &str = "opencode_go_usage_snapshot";

pub(in crate::accounts) fn mount(platform: &str) -> bool {
    matches!(
        platform,
        "openai" | "anthropic" | "kimi" | "zhipu" | "deepseek" | "minimax"
    )
}

pub(in crate::accounts) fn eligible(platform: &str, kind: &str, creds: &Object) -> bool {
    if kind != "apikey" {
        return false;
    }
    if platform == "opencode_go" {
        return creds
            .get("account_mode")
            .and_then(Value::as_str)
            .map(str::trim)
            != Some("zen");
    }
    if !mount(platform) {
        return false;
    }
    let Some(base) = creds.get("base_url").and_then(Value::as_str) else {
        return false;
    };
    // Match the literal official origins and paths before URL normalization.
    base.trim()
        .to_ascii_lowercase()
        .strip_prefix("https://opencode.ai")
        .is_some_and(|suffix| {
            matches!(
                suffix.strip_prefix(":443").unwrap_or(suffix),
                "/zen/go" | "/zen/go/" | "/zen/go/v1" | "/zen/go/v1/"
            )
        })
}

pub(in crate::accounts) fn group(
    keys: &Keys,
    platform: &str,
    kind: &str,
    creds: &Object,
) -> String {
    if eligible(platform, kind, creds)
        && let Some(key) = creds
            .get("api_key")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    {
        return hex::encode(crypto::tag(keys, b"opencode-go-usage", key.as_bytes()));
    }
    String::new()
}
