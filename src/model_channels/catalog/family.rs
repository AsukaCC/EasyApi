//! Model family lookup for the pinned offline pricing catalog.
use super::{Catalog, PINNED, Prices, model_names, number};
use crate::accounts::claude_effort_id;

fn text(input: &str, output: &str, read: &str, write: &str, hour: Option<&str>) -> Prices {
    Prices {
        priority: Default::default(),
        five_minute_write: number(write),
        context: None,
        protected: [false; 3],
        explicit_write: false,
        input: number(input),
        output: number(output),
        read: number(read),
        short_write: number(write),
        hour_write: hour.map(number),
        image_input: 0.into(),
        image_read: 0.into(),
        image_output: 0.into(),
    }
}

fn openai_static(input: &str, output: &str, read: &str, write: &str) -> Prices {
    let mut p = text(input, output, read, write, None);
    p.context = Some(super::LongContext {
        threshold: 272_000,
        inclusive: false,
        input: 2.into(),
        output: bigdecimal::BigDecimal::new(15.into(), 1),
    });
    p
}

fn current_claude(name: &str) -> Option<Prices> {
    match claude_effort_id(name) {
        "claude-fable-5-2" | "claude-mythos-5-2" => {
            Some(text("8e-6", "40e-6", "0.2e-6", "10e-6", Some("16e-6")))
        }
        "claude-sonnet-5-5" => Some(text("2e-6", "10e-6", "0.1e-6", "2.5e-6", Some("4e-6"))),
        base @ ("claude-opus-5-5" | "claude-haiku-5-5") => PINNED.card(base),
        _ => None,
    }
}

// Patterns are ordered by the specificity used in the Go pricing service.
// A missing catalog entry can fall back to an older model of the same family.
const CLAUDE_FAMILIES: &[(&[&str], &[&str])] = &[
    (&["claude-opus-5"], &["claude-opus-4-8"]),
    (
        &["claude-opus-4-8", "claude-opus-4.8"],
        &["claude-opus-4-7"],
    ),
    (
        &["claude-opus-4-7", "claude-opus-4.7"],
        &["claude-opus-4-6"],
    ),
    (&["claude-opus-4-6", "claude-opus-4.6"], &[]),
    (&["claude-opus-4-5", "claude-opus-4.5"], &[]),
    (&["claude-opus-4", "claude-3-opus"], &[]),
    (&["claude-sonnet-4-5", "claude-sonnet-4.5"], &[]),
    (&["claude-sonnet-4", "claude-3-5-sonnet"], &[]),
    (&["claude-3-5-sonnet", "claude-3.5-sonnet"], &[]),
    (&["claude-3-sonnet"], &[]),
    (&["claude-3-5-haiku", "claude-3.5-haiku"], &[]),
    (&["claude-3-haiku"], &[]),
];

fn coarse_family(name: &str) -> Option<&'static str> {
    let contains = |a, b| name.contains(a) || name.contains(b);
    if name.contains("opus") {
        return Some(if contains("opus5", "opus-5") {
            "claude-opus-5"
        } else if contains("4-8", "4.8") {
            "claude-opus-4-8"
        } else if contains("4-7", "4.7") {
            "claude-opus-4-7"
        } else if contains("4-6", "4.6") {
            "claude-opus-4-6"
        } else if contains("4-5", "4.5") {
            "claude-opus-4-5"
        } else {
            "claude-opus-4"
        });
    }
    if name.contains("sonnet") {
        return Some(if contains("4-5", "4.5") {
            "claude-sonnet-4-5"
        } else if contains("3-5", "3.5") {
            "claude-3-5-sonnet"
        } else {
            "claude-sonnet-4"
        });
    }
    name.contains("haiku").then(|| {
        if contains("3-5", "3.5") {
            "claude-3-5-haiku"
        } else {
            "claude-3-haiku"
        }
    })
}

fn claude_catalog(catalog: &Catalog, name: &str) -> Option<Prices> {
    if let Some(card) = current_claude(name) {
        return catalog.card(claude_effort_id(name)).or(Some(card));
    }
    let family = CLAUDE_FAMILIES
        .iter()
        .find(|(patterns, _)| {
            patterns
                .iter()
                .any(|p| name.contains(p) || name.contains(&p.replace('-', "")))
        })
        .or_else(|| {
            let family = coarse_family(name)?;
            CLAUDE_FAMILIES
                .iter()
                .find(|(patterns, _)| patterns[0] == family)
        })?;
    let (patterns, older) = family;
    for pattern in patterns.iter().chain(older.iter()) {
        if let Some((_, entry)) = catalog.0.iter().find(|(id, _)| {
            let lower = id.to_lowercase();
            lower.contains(pattern)
                && !(patterns[0] == "claude-opus-5"
                    && claude_effort_id(&lower) == "claude-opus-5-5")
        }) {
            return entry.token_prices.clone();
        }
    }
    None
}

fn openai_catalog(catalog: &Catalog, name: &str) -> Option<Prices> {
    let card = |id: &str| catalog.card(id);
    // Go fallback structs have no JSON presence flag. Its 5.6 fallbacks
    // also omit the long-context tier published by the offline catalog.
    let static_card = |id: &str| {
        let mut prices = PINNED.card(id)?;
        prices.explicit_write = false;
        if id.starts_with("gpt-5.6-") {
            prices.context = None;
        }
        Some(prices)
    };
    if name.starts_with("gpt-6.2") || name.starts_with("gpt-6.3") {
        return model_names::gpt62_or_63_profile(name)
            .and_then(|id| card(id).or_else(|| static_card(id)));
    }
    if let Some(base) = model_names::gpt61_profile(name) {
        return card(base).or_else(|| {
            if base == "gpt-6.1-sol" {
                Some(openai_static("2e-6", "10e-6", "0.1e-6", "2.5e-6"))
            } else {
                static_card(base)
            }
        });
    }
    if matches!(name, "gpt-6-luna" | "gpt-6-sol") {
        return card(name).or_else(|| static_card(name));
    }
    if name.starts_with("gpt-5.3-codex-spark")
        && let Some(prices) = card("gpt-5.1-codex")
    {
        return Some(prices);
    }
    if let Some((id, date)) = name.rsplit_once('-')
        && date.len() == 8
        && date.bytes().all(|b| b.is_ascii_digit())
        && let Some(prices) = card(id)
    {
        return Some(prices);
    }
    // The Go base-version expression accepts only gpt-N or gpt-N.M.
    let digits = name.strip_prefix("gpt-")?.split('-').next()?;
    let is_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if digits.split_once('.').map_or_else(
        || is_digits(digits),
        |(major, minor)| is_digits(major) && is_digits(minor),
    ) && let Some(prices) = card(&format!("gpt-{digits}"))
    {
        return Some(prices);
    }
    if name.starts_with("gpt-5.3-codex")
        && let Some(prices) = card("gpt-5.2-codex")
    {
        return Some(prices);
    }
    if model_names::astra(name) {
        return Some(openai_static("1e-5", "5e-5", "1e-6", "1.25e-5"));
    }
    for base in ["gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna"] {
        if name.starts_with(base) {
            return static_card(base);
        }
    }
    if matches!(
        name,
        "gpt-image-2.6-flare"
            | "gpt-image-2.6-sunburst"
            | "gpt-image-2.5-flare"
            | "gpt-image-2.5-sunburst"
            | "gpt-image-2.5-flare-2026-09-08"
            | "gpt-image-2.5-sunburst-2026-09-08"
    ) {
        return PINNED.card("gpt-image-2.5-flare");
    }
    if name.starts_with("gpt-image-") {
        return ["gpt-image-2", "gpt-image-1.5", "gpt-image-1"]
            .into_iter()
            .find_map(card);
    }
    card("gpt-5.6-sol")
}

pub(super) fn catalog_family(catalog: &Catalog, primary: &str) -> Option<Prices> {
    claude_catalog(catalog, primary).or_else(|| {
        if primary.starts_with("gpt-") {
            openai_catalog(catalog, primary)
        } else {
            None
        }
    })
}

pub(super) fn billing_family(raw: &str) -> Option<Prices> {
    if let Some(card) = current_claude(raw) {
        return Some(card);
    }
    if raw.contains("fable-5") || raw.contains("fable5") {
        let newer = ["fable-5-1", "fable-5.1", "fable5.1", "fable51"]
            .iter()
            .any(|p| raw.contains(p));
        return Some(text(
            "10e-6",
            "50e-6",
            if newer { "0.25e-6" } else { "1e-6" },
            "12.5e-6",
            Some("20e-6"),
        ));
    }
    if raw.contains("opus") {
        let recent = [
            "opus-5", "opus5", "4.8", "4-8", "4.7", "4-7", "4.6", "4-6", "4.5", "4-5",
        ]
        .iter()
        .any(|p| raw.contains(p));
        return Some(if recent {
            text("5e-6", "25e-6", "0.5e-6", "6.25e-6", None)
        } else {
            text("15e-6", "75e-6", "1.5e-6", "18.75e-6", None)
        });
    }
    if raw.contains("sonnet") {
        return Some(text("3e-6", "15e-6", "0.3e-6", "3.75e-6", None));
    }
    if raw.contains("haiku") {
        return if raw.contains("3-5") || raw.contains("3.5") {
            Some(text("1e-6", "5e-6", "0.1e-6", "1.25e-6", None))
        } else {
            Some(text("0.25e-6", "1.25e-6", "0.03e-6", "0.3e-6", None))
        };
    }
    if raw.contains("claude") {
        return Some(text("3e-6", "15e-6", "0.3e-6", "3.75e-6", None));
    }
    None
}

pub(super) fn static_openai(raw: &str) -> Option<Prices> {
    // The static Codex fallback has a cache write price even if the dynamic
    // GPT-5.3-Codex entry omits it.
    let base = model_names::codex_model(raw);
    if base == "gpt-5.2" {
        return Some(text("1.75e-6", "14e-6", "0.175e-6", "1.75e-6", None));
    }
    if matches!(base, "gpt-5.3-codex" | "gpt-5.3-codex-spark") {
        return Some(text("1.5e-6", "12e-6", "0.15e-6", "1.5e-6", None));
    }
    None
}
