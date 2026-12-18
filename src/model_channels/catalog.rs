//! Model names, providers and per-token USD prices from the pinned EasySub2api offline LiteLLM catalog.
//! catalog.tsv retains entries admitted by PricingService.parsePricingData,
//! sorted by model ID. Static billing fallbacks are not provider catalog entries.
mod context;
mod display;
pub(crate) use context::LongContext;
mod fallback;
mod family;
mod layers;
pub(crate) mod runtime;
use crate::accounts::model_names;

use serde_json::{Number, Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock},
};

#[derive(Clone, Default)]
pub(crate) struct PriorityPrices {
    pub(crate) input: Option<Number>,
    pub(crate) output: Option<Number>,
    pub(crate) read: Option<Number>,
    pub(crate) write: Option<Number>,
}

#[derive(Clone)]
pub(crate) struct Prices {
    pub(crate) context: Option<LongContext>,
    pub(crate) priority: PriorityPrices,
    pub(crate) five_minute_write: Number,
    protected: [bool; 3],
    pub(crate) explicit_write: bool,
    pub(crate) input: Number,
    pub(crate) output: Number,
    pub(crate) short_write: Number,
    pub(crate) hour_write: Option<Number>,
    pub(crate) read: Number,
    pub(crate) image_input: Number,
    pub(crate) image_read: Number,
    pub(crate) image_output: Number,
}

struct Entry {
    quote: display::Quote,
    provider: String,
    base: String,
    token_prices: Option<Prices>,
}

fn number(value: &str) -> Number {
    if value == "-" {
        0.into()
    } else {
        value.parse().expect("pinned catalog decimal")
    }
}

type Document = serde_json::Map<String, Value>;

static PINNED_ROWS: LazyLock<Document> = LazyLock::new(|| {
    let mut lines = include_str!("catalog.tsv").lines();
    let fields: Vec<_> = lines
        .next()
        .expect("catalog header")
        .split('\t')
        .skip(2)
        .collect();
    lines
        .map(|line| {
            let mut cells = line.split('\t');
            let name = cells.next().expect("catalog name");
            let provider = cells.next().expect("catalog provider");
            let mut row = Document::new();
            row.insert("litellm_provider".into(), provider.into());
            for (field, cell) in fields.iter().zip(cells) {
                if cell != "-" {
                    let value = if *field == "mode" {
                        Value::String(cell.into())
                    } else {
                        Value::Number(number(cell))
                    };
                    row.insert((*field).into(), value);
                }
            }
            (name.to_owned(), Value::Object(row))
        })
        .collect()
});

static PINNED: LazyLock<Arc<Catalog>> = LazyLock::new(|| {
    Arc::new(
        Catalog::build(&PINNED_ROWS, &Document::new(), &Document::new())
            .expect("pinned pricing rows"),
    )
});

#[derive(Default)]
pub(crate) struct Catalog(BTreeMap<String, Entry>);

impl Catalog {
    pub(crate) fn pinned() -> &'static Self {
        &PINNED
    }
    pub(super) fn models(&self, provider: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter_map(|(name, entry)| {
                (entry.provider.eq_ignore_ascii_case(provider)
                    && !crate::accounts::dispatch::retired(name))
                .then_some(name.as_str())
            })
            .collect()
    }
    fn card(&self, name: &str) -> Option<Prices> {
        self.0.get(name)?.token_prices.clone()
    }
}

fn base_name(name: &str) -> String {
    name.split('-')
        .filter(|part| {
            !(part.contains(':') || part.len() == 8 && part.chars().all(|c| c.is_ascii_digit()))
        })
        .collect::<Vec<_>>()
        .join("-")
}

fn gemini_tier(model: &str) -> Option<&str> {
    let (base, tier) = model.rsplit_once('-')?;
    (matches!(
        base,
        "gemini-3.6-flash"
            | "gemini-3.7-flash"
            | "gemini-3.8-flash"
            | "gemini-4-argon"
            | "gemini-4-carbon"
    ) && matches!(tier, "high" | "medium" | "low" | "tiered"))
    .then_some(base)
}

fn normalized_name(raw: &str) -> String {
    let canonical = model_names::catalog_name(raw);
    let resource = raw
        .trim_start_matches('/')
        .strip_prefix("models/")
        .unwrap_or(raw.trim_start_matches('/'));
    let resource = resource
        .rsplit("/models/")
        .next()
        .unwrap_or(resource)
        .trim_start_matches('/');
    let name = if canonical.starts_with("gpt-") || canonical.contains("codex") {
        if let Some(base) = model_names::gpt62_or_63_profile(&canonical) {
            base
        } else if let Some(base) = ["gpt-6-sol", "gpt-6-luna"]
            .into_iter()
            .find(|base| model_names::family(&canonical, base))
        {
            base
        } else if model_names::astra(&canonical) {
            "gpt-6-astra"
        } else if canonical == "gpt-5.6"
            || canonical.strip_prefix("gpt-5.6-").is_some_and(|s| {
                s == "max" || model_names::effort(s) || model_names::date_spelling(s)
            })
        {
            "gpt-5.6-sol"
        } else {
            &canonical
        }
    } else {
        gemini_tier(resource).unwrap_or(resource)
    };
    name.to_owned()
}

impl Catalog {
    fn identified(&self, raw: &str, normalized: &str) -> Option<&Entry> {
        let last = raw.rsplit('/').next().unwrap_or(raw);
        let stripped = raw.strip_prefix("models/").unwrap_or(raw);
        let candidates = if gemini_tier(last).is_some() {
            [raw, stripped, last, normalized]
        } else {
            [normalized, raw, stripped, last]
        };
        candidates
            .iter()
            .find_map(|c| self.0.get(c.trim()))
            .or_else(|| {
                let id = model_names::bedrock_claude_id(last)?;
                self.0
                    .get(id)
                    .or_else(|| self.0.get(model_names::without_bedrock_revision(id)))
            })
            .or_else(|| {
                let revision = model_names::vertex_claude_revision(last)?;
                self.0.get(&revision)
            })
            .or_else(|| {
                candidates
                    .iter()
                    .filter(|c| c.contains("-4-5-"))
                    .find_map(|c| self.0.get(c.replace("-4-5-", "-4.5-").as_str()))
            })
            .or_else(|| {
                let base = base_name(candidates[0]);
                self.0.values().find(|entry| entry.base == base)
            })
    }

    pub(crate) fn identifies_token_price(&self, model: &str) -> bool {
        let raw = model.trim().to_lowercase();
        !raw.is_empty()
            && (self
                .identified(&raw, &normalized_name(&raw))
                .is_some_and(|entry| entry.token_prices.is_some())
                || fallback::identified(&raw))
    }

    pub(crate) fn lookup(&self, raw: &str) -> Option<Prices> {
        self.lookup_at(raw, None)
    }

    // A timestamp is supplied only for a catalog-priced call. The editor and
    // configured price cards inherit the ordinary, off-peak catalog units.
    pub(crate) fn lookup_at(&self, raw: &str, pricing_at: Option<i64>) -> Option<Prices> {
        let normalized = normalized_name(raw);
        let mut prices = match self.identified(raw, &normalized) {
            Some(entry) => entry.token_prices.clone(),
            None => family::catalog_family(self, &normalized),
        }
        .or_else(|| fallback::exact(raw).map(fallback::Text::prices))
        .or_else(|| family::billing_family(raw))
        .or_else(|| fallback::provider(raw).map(fallback::Text::prices))
        .or_else(|| family::static_openai(raw))
        .or_else(|| fallback::grok(raw).map(fallback::Text::prices))?;
        if raw.starts_with("deepseek-") {
            let policy =
                fallback::deepseek(raw, pricing_at.is_some_and(fallback::deepseek_peak)).prices();
            if !prices.protected[0] {
                prices.input = policy.input;
            }
            if !prices.protected[1] {
                prices.output = policy.output;
            }
            if !prices.protected[2] {
                prices.read = policy.read;
            }
        } else {
            let canonical = model_names::codex_model(raw);
            let preserves_write = prices.explicit_write
                && (model_names::gpt62_or_63_profile(raw).is_some()
                    || ["gpt-6-sol", "gpt-6-luna"]
                        .iter()
                        .any(|base| model_names::family(&model_names::catalog_name(raw), base)));
            prices.explicit_write = preserves_write;
            if !preserves_write
                && crate::decimal::Decimal::magnitude(&prices.short_write)
                    .is_some_and(|n| n.digits.is_empty())
                && (matches!(canonical, "gpt-5.6-sol" | "gpt-5.6-terra" | "gpt-5.6-luna")
                    || model_names::gpt6_model(canonical))
            {
                let input: bigdecimal::BigDecimal = prices.input.as_str().parse().ok()?;
                let price = input * bigdecimal::BigDecimal::new(125.into(), 2);
                prices.short_write = price.to_string().parse().ok()?;
            }
        }
        Some(prices)
    }

    pub(super) fn default_prices(&self, model: &str) -> Option<Value> {
        let price = self.lookup(&model.trim().to_lowercase())?;
        Some(json!({
            "found": true, "input_price":price.input, "output_price":price.output,
            "cache_write_price":price.short_write, "cache_write_1h_price":price.hour_write,
            "cache_read_price":price.read, "image_input_price":price.image_input,
            "image_cache_read_price":price.image_read, "image_output_price":price.image_output
        }))
    }
}

impl Catalog {
    pub(crate) fn has_no_base(&self, model: &str) -> bool {
        // Transport admission remains conservative for spellings whose historical
        // OpenAI price may be needed even when absent from the editor catalog.
        let name = model_names::catalog_name(model);
        !name.starts_with("gpt-")
            && !name.contains("codex")
            && !crate::accounts::dispatch::retired(model)
            && self.lookup(&model.trim().to_lowercase()).is_none()
    }

    #[cfg(test)]
    pub(crate) fn from_test_rows(rows: &Document) -> Self {
        Self::build(rows, &Document::new(), &Document::new()).unwrap()
    }
}

#[cfg(test)]
mod response_price_tests {
    use super::*;

    #[test]
    fn bedrock_profile_price_overrides_the_shared_model_entry() {
        let id = "us.anthropic.claude-opus-4-6-v1";
        let arn = format!("arn:aws:bedrock:us-east-1:000000000000:inference-profile/{id}");
        let catalog = Catalog::from_test_rows(
            json!({
                (arn.as_str()): {"input_cost_per_token": 3},
                (id): {"input_cost_per_token": 2},
                "claude-opus-4-6": {"input_cost_per_token": 1}
            })
            .as_object()
            .unwrap(),
        );
        assert_eq!(catalog.lookup(&arn).unwrap().input, Number::from(3));
        assert_eq!(
            catalog
                .lookup(&arn.replace("us-east-1", "us-west-2"))
                .unwrap()
                .input,
            Number::from(2)
        );
        let foundation = "arn:aws:bedrock:us-west-2::foundation-model/anthropic.claude-opus-4-6-v1";
        assert_eq!(catalog.lookup(foundation).unwrap().input, Number::from(1));
    }

    #[test]
    fn deepseek_peak_uses_beijing_workdays_and_preserves_field_overrides() {
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        let name = "deepseek-v4-pro";
        let catalog = Catalog::build(
            json!({(name): {"input_cost_per_token": 1, "cache_creation_input_token_cost": 3}})
                .as_object()
                .unwrap(),
            &Document::new(),
            json!({(name): {"input_cost_per_token": 0, "cache_read_input_token_cost": 2}})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        for (timestamp, expected) in [
            ("2026-11-27T00:59:59Z", "1.98e-6"),
            ("2026-11-27T01:00:00Z", "3.96e-6"),
            ("2026-11-27T03:59:59Z", "3.96e-6"),
            ("2026-11-27T04:00:00Z", "1.98e-6"),
            ("2026-11-27T06:00:00Z", "3.96e-6"),
            ("2026-11-27T09:59:59Z", "3.96e-6"),
            ("2026-11-27T10:00:00Z", "1.98e-6"),
            ("2026-11-28T09:00:00+08:00", "1.98e-6"),
            ("2026-11-29T09:00:00+08:00", "1.98e-6"),
            ("2026-11-30T09:00:00+08:00", "3.96e-6"),
        ] {
            let price = catalog.lookup_at(name, Some(at(timestamp))).unwrap();
            assert_eq!(price.input, Number::from(0));
            assert_eq!(price.read, Number::from(2));
            assert_eq!(price.short_write, Number::from(3));
            assert_eq!(
                price
                    .output
                    .as_str()
                    .parse::<bigdecimal::BigDecimal>()
                    .unwrap(),
                expected.parse::<bigdecimal::BigDecimal>().unwrap(),
                "{timestamp}"
            );
        }
    }

    #[test]
    fn declared_model_requires_a_token_entry_or_exact_builtin_key() {
        let catalog = Catalog::from_test_rows(
            &serde_json::from_value(json!({
                "fixture-name": {"input_cost_per_token": 0},
                "fixture-image": {"output_cost_per_image": 0.1}
            }))
            .unwrap(),
        );
        for name in [
            "  FIXTURE-NAME  ",
            "models/fixture-name",
            "fixture-name-20251101",
            "gpt-5.4-nano",
            "qwen3-embedding-0-6b",
            "claude-fable-5-2",
            "gpt-6.2-sol",
        ] {
            assert!(catalog.identifies_token_price(name), "{name}");
        }
        for name in [
            "fixture-image",
            "unknown-haiku",
            "grok-5-video",
            "unknown",
            "glm-4.5air",
            "models/qwen3-embedding-8b",
            "",
        ] {
            assert!(!catalog.identifies_token_price(name), "{name}");
        }
        assert!(catalog.lookup("unknown-haiku").is_some());
    }
}
