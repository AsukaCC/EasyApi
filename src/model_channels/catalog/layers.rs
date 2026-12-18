use super::{Catalog, Document, Entry, Prices, base_name};
use anyhow::{Result, ensure};
use bigdecimal::BigDecimal;
use serde_json::{Number, Value};

const TEXT: [&str; 3] = [
    "input_cost_per_token",
    "output_cost_per_token",
    "cache_read_input_token_cost",
];
const NUMERIC: &[&str] = &[
    "input_cost_per_token",
    "output_cost_per_token",
    "cache_read_input_token_cost",
    "input_cost_per_token_priority",
    "output_cost_per_token_priority",
    "cache_read_input_token_cost_priority",
    "cache_creation_input_token_cost",
    "cache_creation_input_token_cost_priority",
    "cache_creation_input_token_cost_above_1hr",
    "long_context_input_cost_multiplier",
    "long_context_output_cost_multiplier",
    "output_cost_per_image",
    "input_cost_per_image_token",
    "cache_read_input_image_token_cost",
    "output_cost_per_image_token",
];

fn entry(name: &str, base: &Value, patch: Option<&Value>) -> Option<Entry> {
    if name == "sample_spec" {
        return None;
    }
    let patch = patch.and_then(Value::as_object);
    let mut fields = base
        .as_object()
        .cloned()
        .or_else(|| patch.map(|_| Document::new()))?;
    if let Some(patch) = patch {
        for (key, value) in patch {
            if value.is_null() {
                fields.remove(key);
            } else {
                fields.insert(key.clone(), value.clone());
            }
        }
    }
    for field in NUMERIC {
        if let Some(v) = fields.get(*field).filter(|v| !v.is_null()) {
            let n = v.as_number()?;
            let d = n.as_str().parse::<BigDecimal>().ok()?;
            if d < 0 || d.fractional_digit_count().unsigned_abs() > 4096 || n.as_f64().is_none() {
                return None;
            }
        }
    }
    for key in ["supports_service_tier", "supports_prompt_caching"] {
        if fields
            .get(key)
            .is_some_and(|v| !v.is_null() && !v.is_boolean())
        {
            return None;
        }
    }
    if fields
        .get("long_context_input_token_threshold")
        .is_some_and(|v| !v.is_null() && v.as_i64().is_none())
        || fields
            .get("mode")
            .is_some_and(|v| !v.is_null() && !v.is_string())
    {
        return None;
    }
    let provider = match fields.get("litellm_provider") {
        Some(v) if !v.is_null() => v.as_str()?,
        _ => "",
    };
    let price = |k: &str| fields.get(k).and_then(Value::as_number);
    let unit = |k: &str| price(k).cloned().unwrap_or_else(|| 0.into());
    let token = price(TEXT[0]).is_some() || price(TEXT[1]).is_some();
    if !token
        && ![
            "output_cost_per_image",
            "input_cost_per_image_token",
            "cache_read_input_image_token_cost",
            "output_cost_per_image_token",
        ]
        .iter()
        .any(|f| price(f).is_some())
    {
        return None;
    }
    let token_prices = token.then(|| {
        let short_write = unit("cache_creation_input_token_cost");
        let hour_write = price("cache_creation_input_token_cost_above_1hr")
            .filter(|n| {
                let decimal =
                    |n: &Number| n.as_str().parse::<BigDecimal>().expect("validated price");
                decimal(n) > decimal(&short_write)
            })
            .cloned();
        Prices {
            priority: super::PriorityPrices {
                input: price("input_cost_per_token_priority").cloned(),
                output: price("output_cost_per_token_priority").cloned(),
                read: price("cache_read_input_token_cost_priority").cloned(),
                write: price("cache_creation_input_token_cost_priority").cloned(),
            },
            five_minute_write: short_write.clone(),
            context: super::LongContext::parse(&fields, provider),
            protected: TEXT.map(|k| patch.and_then(|p| p.get(k)).is_some_and(Value::is_number)),
            explicit_write: price("cache_creation_input_token_cost").is_some(),
            input: unit(TEXT[0]),
            output: unit(TEXT[1]),
            read: unit(TEXT[2]),
            short_write,
            hour_write,
            image_input: unit("input_cost_per_image_token"),
            image_read: unit("cache_read_input_image_token_cost"),
            image_output: unit("output_cost_per_image_token"),
        }
    });
    Some(Entry {
        quote: super::display::Quote::from_fields(&fields, token),
        provider: provider.to_owned(),
        base: base_name(&name.to_lowercase()),
        token_prices,
    })
}

impl Catalog {
    pub(super) fn build(
        main: &Document,
        fallback: &Document,
        overrides: &Document,
    ) -> Result<Self> {
        let mut catalog = Catalog::default();
        for source in [main, fallback, overrides] {
            for (name, base) in source {
                if !catalog.0.contains_key(name)
                    && let Some(row) = entry(name, base, overrides.get(name))
                {
                    catalog.0.insert(name.clone(), row);
                }
            }
            if std::ptr::eq(source, main) {
                ensure!(!catalog.0.is_empty(), "no valid base pricing entries");
            }
        }
        Ok(catalog)
    }
}
