//! Built-in provider price cards in the pinned BillingService.getFallbackPricing.
//! Rates are USD per token and remain separate from provider catalog listings.
use super::{Prices, number};

#[derive(Clone, Copy)]
pub(super) struct Text {
    input: &'static str,
    output: &'static str,
    read: &'static str,
    image_input: &'static str,
}

impl Text {
    const fn new(input: &'static str, output: &'static str, read: &'static str) -> Self {
        Self {
            input,
            output,
            read,
            image_input: "0",
        }
    }
    pub(super) fn prices(self) -> Prices {
        Prices {
            priority: Default::default(),
            five_minute_write: 0.into(),
            context: None,
            protected: [false; 3],
            explicit_write: false,
            input: number(self.input),
            output: number(self.output),
            read: number(self.read),
            short_write: 0.into(),
            hour_write: None,
            image_input: number(self.image_input),
            image_read: 0.into(),
            image_output: 0.into(),
        }
    }
}

const FLASH: Text = Text::new("2.2e-7", "6.6e-7", "7e-9");
const PRO: Text = Text::new("6.6e-7", "1.98e-6", "2.2e-8");

pub(super) fn deepseek_peak(timestamp: i64) -> bool {
    use chrono::{Datelike, Timelike, Weekday};
    // Both UTC windows are on the same calendar date in fixed UTC+8.
    chrono::DateTime::from_timestamp(timestamp, 0).is_some_and(|utc| {
        matches!(utc.hour(), 1..=3 | 6..=9) && !matches!(utc.weekday(), Weekday::Sat | Weekday::Sun)
    })
}

pub(super) fn deepseek(raw: &str, peak: bool) -> Text {
    match (raw.contains("deepseek-v4-pro"), peak) {
        (true, true) => Text::new("1.32e-6", "3.96e-6", "4.4e-8"),
        (false, true) => Text::new("4.4e-7", "1.32e-6", "1.4e-8"),
        (true, false) => PRO,
        (false, false) => FLASH,
    }
}

// First substring match wins. Keep specialized SKUs before their families.
const PROVIDERS: &[(&[&str], Text)] = &[
    (
        &["glm-5.2", "glm-5.1"],
        Text::new("1.4e-6", "4.4e-6", "0.26e-6"),
    ),
    (
        &["glm-5-turbo", "glm-5turbo"],
        Text::new("1.2e-6", "4e-6", "0.24e-6"),
    ),
    (&["glm-5"], Text::new("1e-6", "3.2e-6", "0.2e-6")),
    (
        &["glm-4.7-flashx"],
        Text::new("0.07e-6", "0.4e-6", "0.01e-6"),
    ),
    (&["glm-4.7-flash"], Text::new("0", "0", "0")),
    (
        &["glm-4.7", "glm-4.6"],
        Text::new("0.6e-6", "2.2e-6", "0.11e-6"),
    ),
    (&["glm-4.5-flash"], Text::new("0", "0", "0")),
    (
        &["glm-4.5-x", "glm-4.5x"],
        Text::new("2.2e-6", "8.9e-6", "0.45e-6"),
    ),
    (
        &["glm-4.5-airx", "glm-4.5airx"],
        Text::new("1.1e-6", "4.5e-6", "0.22e-6"),
    ),
    (
        &["glm-4.5-air", "glm-4.5air"],
        Text::new("0.2e-6", "1.1e-6", "0.03e-6"),
    ),
    (&["glm-4.5"], Text::new("0.6e-6", "2.2e-6", "0.11e-6")),
    (&["glm-4-32b"], Text::new("0.1e-6", "0.1e-6", "0")),
    (
        &["kimi-for-coding", "kimi-k2.6", "kimi-k2-6"],
        Text::new("0.95e-6", "4e-6", "0.15e-6"),
    ),
    (
        &["kimi-k2.5", "kimi-k2-5"],
        Text::new("0.60e-6", "3e-6", "0.098e-6"),
    ),
    (
        &["kimi-k2", "kimi/k2"],
        Text::new("0.56e-6", "2.24e-6", "0.14e-6"),
    ),
    (&["minimax-m3"], Text::new("0.60e-6", "2.40e-6", "0.12e-6")),
    (
        &["minimax-m2.7-highspeed", "minimax-m2-7-highspeed"],
        Text::new("0.60e-6", "2.40e-6", "0.06e-6"),
    ),
    (
        &["minimax-m2.7", "minimax-m2-7"],
        Text::new("0.30e-6", "1.20e-6", "0.06e-6"),
    ),
    (
        &["minimax-m2", "minimax-m-2"],
        Text::new("0.30e-6", "1.20e-6", "0.03e-6"),
    ),
    (
        &["doubao-embedding-vision"],
        Text {
            image_input: "0.252e-6",
            ..Text::new("0.098e-6", "0", "0")
        },
    ),
];

fn grok_text(model: &str) -> bool {
    let native = ["xai/", "x-ai/", "grok/"]
        .iter()
        .find_map(|p| model.strip_prefix(p))
        .unwrap_or(model)
        .trim();
    let text = matches!(native, "grok" | "grok-latest")
        || ["grok-build", "grok-composer", "composer-"]
            .iter()
            .any(|p| native.starts_with(p))
        || native
            .strip_prefix("grok-")
            .and_then(|s| s.bytes().next())
            .is_some_and(|b| b.is_ascii_digit());
    text && ![
        "imagine",
        "image",
        "video",
        "audio",
        "speech",
        "tts",
        "transcribe",
        "realtime",
    ]
    .iter()
    .any(|p| native.contains(p))
}

pub(super) fn exact(raw: &str) -> Option<Text> {
    let last = raw.rsplit('/').next()?;
    match super::gemini_tier(last).unwrap_or(last) {
        "gemini-4-hydrogen" => return Some(Text::new("1.5e-6", "7.5e-6", "0.075e-6")),
        "gemini-4-argon" | "gemini-4-carbon" => return Some(Text::new("4e-6", "20e-6", "0.2e-6")),
        "k3.1-pro" => return Some(Text::new("2e-6", "10e-6", "0.2e-6")),
        "k3.1-pro-highspeed" => return Some(Text::new("4e-6", "20e-6", "0.2e-6")),
        _ => {}
    }
    if let Some(size) = last
        .strip_prefix("qwen3-embedding-")
        .or_else(|| last.strip_prefix("qwen3-reranker-"))
    {
        let input = match size {
            "8b" => Some("0.04e-6"),
            "4b" => Some("0.02e-6"),
            "0.6b" | "0-6b" => Some("0.01e-6"),
            _ => None,
        };
        if let Some(input) = input {
            return Some(Text::new(input, "0", "0"));
        }
    }
    if raw == "jev-latest" {
        return Some(Text::new("0.042e-6", "0", "0"));
    }
    None
}

pub(super) fn provider(raw: &str) -> Option<Text> {
    let last = raw.rsplit('/').next()?;
    if raw.contains("deepseek-v4-flash") {
        return Some(FLASH);
    }
    if raw.contains("deepseek-v4-pro") || raw.starts_with("deepseek-") {
        return Some(deepseek(raw, false));
    }
    if let Some((_, price)) = PROVIDERS
        .iter()
        .find(|(patterns, _)| patterns.iter().any(|p| raw.contains(p)))
    {
        return Some(*price);
    }
    if matches!(last, "k3" | "k3-256k" | "kimi-k3") {
        return Some(Text::new("3e-6", "15e-6", "0.30e-6"));
    }
    None
}

pub(super) fn grok(raw: &str) -> Option<Text> {
    let grok = match raw {
        "grok-4.6" | "grok-4.6-latest" | "grok-4.7" | "grok-4.7-latest" => {
            Text::new("2e-6", "6e-6", "0.5e-6")
        }
        "grok-4.3"
        | "grok-4.20-0309-reasoning"
        | "grok-4.20-0309-non-reasoning"
        | "grok-4.20-multi-agent-0309"
        | "grok-4.20-reasoning"
        | "grok-4.20-non-reasoning" => Text::new("1.25e-6", "2.5e-6", "0.2e-6"),
        "grok-build"
        | "grok-build-latest"
        | "grok-build-0.1"
        | "grok-composer"
        | "grok-composer-2.5-fast"
        | "composer-2.5" => Text::new("1e-6", "2e-6", "0.2e-6"),
        _ if grok_text(raw) => Text::new("2e-6", "6e-6", "0.3e-6"),
        _ => return None,
    };
    Some(grok)
}

// Exact map keys installed by BillingService.initFallbackPricing at the pinned revision.
// Family aliases accepted by the ordinary price lookup cannot establish price identity.
pub(super) fn identified(name: &str) -> bool {
    matches!(
        name,
        "claude-3-5-haiku"
            | "claude-3-5-sonnet"
            | "claude-3-haiku"
            | "claude-3-opus"
            | "claude-fable-5"
            | "claude-fable-5-1"
            | "claude-fable-5-2"
            | "claude-haiku-5-5"
            | "claude-mythos-5-2"
            | "claude-opus-4.5"
            | "claude-opus-4.6"
            | "claude-opus-4.7"
            | "claude-opus-4.8"
            | "claude-opus-5"
            | "claude-opus-5-5"
            | "claude-sonnet-4"
            | "claude-sonnet-5-5"
            | "deepseek-v4-flash"
            | "deepseek-v4-flash-vision-exp"
            | "deepseek-v4-pro"
            | "doubao-embedding-vision"
            | "gemini-4-argon"
            | "gemini-4-carbon"
            | "k3.1-pro"
            | "k3.1-pro-highspeed"
            | "gemini-4-hydrogen"
            | "glm-4-32b-0414-128k"
            | "glm-4.5"
            | "glm-4.5-air"
            | "glm-4.5-airx"
            | "glm-4.5-flash"
            | "glm-4.5-x"
            | "glm-4.6"
            | "glm-4.7"
            | "glm-4.7-flash"
            | "glm-4.7-flashx"
            | "glm-5"
            | "glm-5-turbo"
            | "glm-5.1"
            | "glm-5.2"
            | "gpt-5.2"
            | "gpt-5.3-codex"
            | "gpt-5.4"
            | "gpt-5.4-mini"
            | "gpt-5.4-nano"
            | "gpt-5.5"
            | "gpt-5.5-pro"
            | "gpt-5.6-luna"
            | "gpt-5.6-sol"
            | "gpt-5.6-terra"
            | "gpt-6-astra"
            | "gpt-6-luna"
            | "gpt-6-sol"
            | "gpt-6.1-sol"
            | "gpt-6.1-terra"
            | "gpt-6.3-astra"
            | "gpt-6.2-astra"
            | "gpt-6.2-sol"
            | "grok-4.3"
            | "grok-4.5"
            | "grok-4.6"
            | "grok-4.7"
            | "grok-build-0.1"
            | "jev-latest"
            | "kimi-for-coding"
            | "kimi-k2"
            | "kimi-k2-thinking"
            | "kimi-k2.5"
            | "kimi-k2.6"
            | "kimi-k3"
            | "minimax-m2"
            | "minimax-m2.1"
            | "minimax-m2.5"
            | "minimax-m2.7"
            | "minimax-m2.7-highspeed"
            | "minimax-m3"
            | "qwen3-embedding-0-6b"
            | "qwen3-embedding-0.6b"
            | "qwen3-embedding-4b"
            | "qwen3-embedding-8b"
            | "qwen3-reranker-0-6b"
            | "qwen3-reranker-0.6b"
            | "qwen3-reranker-4b"
            | "qwen3-reranker-8b"
    )
}
