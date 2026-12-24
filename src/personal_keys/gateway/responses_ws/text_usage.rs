//! Native Responses counters. A missing TTL breakdown keeps the reported aggregate.
use super::super::{CacheWrites, TextTokens, tariff::Limits};
use serde_json::{Value, json};

const INPUT_DETAILS: [&str; 2] = ["input_tokens_details", "prompt_tokens_details"];
const READ: [&str; 4] = [
    "cache_read_input_tokens",
    "cache_read_tokens",
    "cached_tokens",
    "prompt_cache_hit_tokens",
];
const WRITE: [&str; 4] = [
    "cache_write_tokens",
    "cache_creation_input_tokens",
    "cache_write_input_tokens",
    "cache_creation_tokens",
];

pub(super) fn integer(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| {
        let n = crate::groups::point_units(v.as_number()?.as_str(), 0).ok()?;
        n.try_into().ok()
    })
}

fn nested<'a>(usage: &'a Value, fields: &[&str]) -> Option<&'a Value> {
    fields
        .iter()
        .find_map(|field| INPUT_DETAILS.iter().find_map(|d| usage[*d].get(*field)))
}

fn cache_writes(u: &Value) -> Option<CacheWrites> {
    let total = match nested(u, &["cache_write_tokens", "cache_creation_tokens"]) {
        Some(Value::Null) => 0,
        Some(v) => integer(v)?,
        None => WRITE
            .iter()
            .filter_map(|k| u.get(*k))
            .filter_map(integer)
            .find(|&n| n > 0)
            .unwrap_or(0),
    };
    let total = u32::try_from(total).ok()?;
    let pair = reported_ttls(u, total);
    let (short, long) = pair.unwrap_or_default();
    Some(CacheWrites {
        total,
        short,
        long,
        ..Default::default()
    })
}

fn reported_ttls(usage: &Value, total: u32) -> Option<(u32, u32)> {
    let details = nested(usage, &["cache_write_tokens_details"])?;
    let short: u32 = integer(&details["ttl_30m_tokens"])?.try_into().ok()?;
    let long: u32 = integer(&details["ttl_12h_tokens"])?.try_into().ok()?;
    (short.checked_add(long) == Some(total)).then_some((short, long))
}

fn text_details(key: &str, details: &Value, output: u64, images: bool) -> bool {
    details.is_null()
        || details.as_object().is_some_and(|obj| {
            obj.iter().all(|(field, v)| {
                if INPUT_DETAILS.contains(&key) {
                    match field.as_str() {
                        "image_tokens" | "text_tokens" if images => integer(v).is_some(),
                        "cached_tokens" | "cache_write_tokens" | "cache_creation_tokens" => {
                            v.is_null() || integer(v).is_some()
                        }
                        "cache_write_tokens_details" => true,
                        "cached_tokens_details" => {
                            v.is_null()
                                || v.as_object().is_some_and(|m| {
                                    m.iter().all(|(k, v)| {
                                        if k == "text_tokens" || images && k == "image_tokens" {
                                            integer(v).is_some()
                                        } else {
                                            integer(v) == Some(0)
                                        }
                                    })
                                })
                        }
                        _ => integer(v) == Some(0),
                    }
                } else if field == "reasoning_tokens" {
                    integer(v).is_some_and(|n| n <= output)
                } else {
                    integer(v) == Some(0)
                }
            })
        })
}

pub(super) fn count(usage: &Value, primary: &str, alternative: &str) -> Option<u64> {
    match usage.get(primary).filter(|v| !v.is_null()).map(integer) {
        Some(Some(0)) | None if usage.get(alternative).is_some() => integer(&usage[alternative]),
        Some(value) => value,
        None => None,
    }
}

pub(super) fn parse(u: &Value, limits: Limits, max: u64) -> Option<TextTokens> {
    parse_input(u, limits, max, false)
}

pub(super) fn parse_input(u: &Value, limits: Limits, max: u64, images: bool) -> Option<TextTokens> {
    parse_counters(u, limits, max, images, false)
}

// Chat providers can omit an unused aggregate. A missing prompt count can
// still have a billable cache bucket. Invalid or negative counters remain errors.
pub(super) fn parse_chat(
    u: &Value,
    limits: Limits,
    max: u64,
    platform: &str,
    image_input: bool,
) -> Option<TextTokens> {
    let grok = platform == "grok";
    parse_counters(
        u,
        limits,
        max,
        grok || platform == "openai" && image_input,
        grok,
    )
}

fn parse_counters(
    u: &Value,
    limits: Limits,
    max: u64,
    images: bool,
    optional_totals: bool,
) -> Option<TextTokens> {
    let obj = u.as_object()?;
    let total = |primary: &str, alternative: &str| {
        if optional_totals && u[primary].is_null() && u[alternative].is_null() {
            Some(0)
        } else {
            count(u, primary, alternative)
        }
    };
    let input = total("input_tokens", "prompt_tokens")?;
    let output = total("output_tokens", "completion_tokens")?;
    if !limits.contains(input, output)
        || output > max
        || u.get("total_tokens")
            .is_some_and(|v| integer(v) != Some(input + output))
    {
        return None;
    }
    for (k, v) in obj {
        match k.as_str() {
            "input_tokens" | "prompt_tokens" | "output_tokens" | "completion_tokens"
            | "total_tokens" => (),
            "input_tokens_details"
            | "prompt_tokens_details"
            | "output_tokens_details"
            | "completion_tokens_details" => {
                if !text_details(k, v, output, images) {
                    return None;
                }
            }
            // Responses may attach attribution metadata alongside the counters.
            // It is not an additional token bucket. Keep validating every sibling.
            "attribution" if v.is_object() => (),
            // DeepSeek includes misses in prompt_tokens. This detail never adds a second charge.
            "prompt_cache_miss_tokens" if integer(v).is_some_and(|n| n <= input) => (),
            // Codex Proxy RS also accepts this top-level subset of output tokens.
            "reasoning_tokens" if integer(v).is_some_and(|n| n <= output) => (),
            key if READ.contains(&key) || WRITE.contains(&key) => {
                if !v.is_null() {
                    integer(v)?;
                }
            }
            _ if integer(v) == Some(0) => (),
            _ => return None,
        }
    }
    split_input(u, input, output, images, optional_totals, limits)
}

fn input_details(u: &Value, images: bool) -> Option<(u64, u64, u64)> {
    let details = INPUT_DETAILS
        .iter()
        .map(|k| &u[*k]["cached_tokens_details"])
        .find(|v| images && v.get("image_tokens").is_some() || v.get("text_tokens").is_some());
    let detail_count = |field: &str| {
        details
            .and_then(|v| v.get(field))
            .and_then(integer)
            .unwrap_or(0)
    };
    let cached_images = detail_count("image_tokens");
    let cached = match nested(u, &["cached_tokens"]).or_else(|| READ.iter().find_map(|k| u.get(*k)))
    {
        Some(Value::Null) => 0,
        Some(v) => integer(v)?,
        None => detail_count("text_tokens").checked_add(cached_images)?,
    };
    let image_total = INPUT_DETAILS
        .iter()
        .filter_map(|k| integer(&u[*k]["image_tokens"]))
        .find(|&n| n > 0)
        .unwrap_or(0);
    Some((cached, image_total, cached_images))
}

fn split_input(
    u: &Value,
    input: u64,
    output: u64,
    images: bool,
    optional_totals: bool,
    limits: Limits,
) -> Option<TextTokens> {
    let (cached, image_total, cached_images) = input_details(u, images)?;
    if (!optional_totals && cached > input) || image_total > input {
        return None;
    }
    let writes = cache_writes(u)?;
    let accounted = cached.checked_add(u64::from(writes.total))?;
    // Upstream clamps the uncached bucket to zero when providers over-report detail.
    let ordinary = input.saturating_sub(accounted);
    if !limits.contains(ordinary + accounted, output) {
        return None;
    }
    Some(TextTokens {
        images: super::super::ImageTokens {
            generated: 0,
            input: image_total.try_into().ok()?,
            cached: cached_images.min(cached).min(image_total).try_into().ok()?,
        },
        input: ordinary,
        output,
        cached,
        writes,
    })
}

/// Embeddings providers may return either count vocabulary or just a total.
pub(super) fn embeddings(usage: &Value) -> Option<TextTokens> {
    let count = |v: &Value| {
        integer(v)
            .or_else(|| v.as_str()?.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    let positive = |keys: &[&str]| {
        keys.iter()
            .map(|k| count(&usage[*k]))
            .find(|&n| n > 0)
            .unwrap_or(0)
    };
    let input = positive(&["prompt_tokens", "input_tokens", "total_tokens"]);
    let output = positive(&["completion_tokens", "output_tokens"]);
    let images = ["prompt_tokens_details", "input_tokens_details"]
        .iter()
        .map(|k| count(&usage[*k]["image_tokens"]))
        .find(|&n| n > 0)
        .unwrap_or(0);
    let cached = match nested(usage, &["cached_tokens"])
        .or_else(|| READ.iter().find_map(|k| usage.get(*k)))
    {
        Some(v) => count(v),
        None => {
            let mut cached = 0;
            for key in INPUT_DETAILS {
                let details = &usage[key]["cached_tokens_details"];
                if details.get("text_tokens").is_some() || details.get("image_tokens").is_some() {
                    cached = count(&details["text_tokens"])
                        .checked_add(count(&details["image_tokens"]))?;
                    break;
                }
            }
            cached
        }
    };
    let writes = nested(usage, &["cache_write_tokens", "cache_creation_tokens"])
        .map_or_else(|| positive(&WRITE), count);
    if images > input
        || !super::super::Tariff::Embeddings
            .limits()?
            .contains(input.max(cached.checked_add(writes)?), output)
    {
        return None;
    }
    Some(TextTokens {
        input: input.saturating_sub(cached + writes),
        output,
        cached,
        images: super::super::ImageTokens {
            generated: 0,
            input: images.try_into().ok()?,
            cached: 0,
        },
        writes: CacheWrites {
            total: writes.try_into().ok()?,
            ..Default::default()
        },
    })
}

/// Images replies may omit usage entirely. Only the reported counters enter
/// the receipt. Hosted image tools may supply image details separately.
pub(in crate::personal_keys::gateway) fn image_usage(
    reply: &Value,
) -> Option<(TextTokens, u32, u32)> {
    let Some((u, tool)) = [
        reply,
        &reply["response"],
        &reply["data"],
        &reply["data"]["response"],
    ]
    .into_iter()
    .find(|v| v["usage"].is_object())
    .map(|v| (&v["usage"], &v["tool_usage"]["image_gen"])) else {
        return Some((TextTokens::default(), 0, 0));
    };
    let total = |primary: &str, alt: &str| {
        if u[primary].is_null() && u[alt].is_null() {
            Some(0)
        } else {
            count(u, primary, alt)
        }
    };
    let input = total("input_tokens", "prompt_tokens")?;
    let output = total("output_tokens", "completion_tokens")?;
    let limits = Limits {
        input: u32::MAX.into(),
        output: u32::MAX.into(),
        context: None,
    };
    if !limits.contains(input, output) {
        return None;
    }
    let (cached, image_total, cached_images) = input_details(u, true)?;
    let cached = u32::try_from(cached).ok()?;
    let writes = cache_writes(u)?;
    // A provider can report image or cache details without repeating its
    // input total in this event. Keep the actual counters independent.
    let mut tokens = TextTokens {
        input: input.saturating_sub(u64::from(cached) + u64::from(writes.total)),
        output,
        cached: cached.into(),
        writes,
        images: super::super::ImageTokens {
            generated: 0,
            input: image_total.try_into().ok()?,
            cached: cached_images
                .min(image_total)
                .min(cached.into())
                .try_into()
                .ok()?,
        },
    };
    let images = |details: &Value| -> Option<u32> {
        match details.get("image_tokens") {
            None | Some(Value::Null) => Some(0),
            Some(n) => integer(n)?.try_into().ok(),
        }
    };
    if tokens.images.input == 0 {
        tokens.images.input = images(&tool["input_tokens_details"])?;
    }
    let mut generated = 0;
    for details in [
        &u["output_tokens_details"],
        &u["completion_tokens_details"],
        &tool["output_tokens_details"],
    ] {
        generated = images(details)?;
        if generated > 0 {
            break;
        }
    }
    Some((tokens, input as u32, generated))
}

/// Forward the provider's image counters in their original envelope. A tool
/// counter can supply a price component without replacing the main usage.
pub(super) fn public_image_details(response: &mut Value, raw: &Value) {
    fn details(dst: &mut Value, src: &Value) {
        for bucket in [
            "input_tokens_details",
            "prompt_tokens_details",
            "output_tokens_details",
            "completion_tokens_details",
        ] {
            for key in ["image_tokens", "text_tokens", "cached_tokens"] {
                if let Some(n) = integer(&src[bucket][key]) {
                    dst[bucket][key] = n.into();
                }
            }
            for key in ["image_tokens", "text_tokens"] {
                if let Some(n) = integer(&src[bucket]["cached_tokens_details"][key]) {
                    dst[bucket]["cached_tokens_details"][key] = n.into();
                }
            }
        }
    }
    details(&mut response["usage"], &raw["usage"]);
    let src = &raw["tool_usage"]["image_gen"];
    if src.is_object() {
        let mut tool = json!({});
        for key in ["input_tokens", "output_tokens", "total_tokens"] {
            if let Some(n) = integer(&src[key]) {
                tool[key] = n.into();
            }
        }
        details(&mut tool, src);
        response["tool_usage"]["image_gen"] = tool;
    }
}

// Project only known counters when rebuilding a WS event for the client.
pub(super) fn public_usage(src: &Value, tokens: TextTokens) -> Value {
    let mut usage = json!({"input_tokens":count(src,"input_tokens","prompt_tokens"),"output_tokens":tokens.output});
    if let Some(n) = integer(&src["total_tokens"]) {
        usage["total_tokens"] = n.into();
    }
    if let Some(n) = integer(&src["output_tokens_details"]["reasoning_tokens"])
        .or_else(|| integer(&src["completion_tokens_details"]["reasoning_tokens"]))
    {
        usage["output_tokens_details"] = json!({"reasoning_tokens":n});
    }
    if tokens.cached > 0
        || nested(src, &["cached_tokens"]).is_some()
        || READ.iter().any(|k| src.get(*k).is_some())
    {
        usage["input_tokens_details"]["cached_tokens"] = tokens.cached.into();
    }
    if tokens.writes.total > 0
        || nested(src, &["cache_write_tokens", "cache_creation_tokens"]).is_some()
        || WRITE.iter().any(|k| src.get(*k).is_some())
    {
        usage["input_tokens_details"]["cache_write_tokens"] = tokens.writes.total.into();
        if reported_ttls(src, tokens.writes.total).is_some() {
            usage["input_tokens_details"]["cache_write_tokens_details"] =
                json!({"ttl_30m_tokens":tokens.writes.short,"ttl_12h_tokens":tokens.writes.long});
        }
    }
    usage
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_reasoning_tokens_are_already_in_output() {
        let limits = Limits {
            input: 100,
            output: 10,
            context: None,
        };
        let mut usage = json!({"prompt_tokens":12,"completion_tokens":5,"cached_tokens":3,"reasoning_tokens":4});
        let tokens = parse(&usage, limits, 5).unwrap();
        assert_eq!((tokens.input, tokens.cached, tokens.output), (9, 3, 5));
        usage["reasoning_tokens"] = json!(6);
        assert!(parse(&usage, limits, 5).is_none());
    }

    #[test]
    fn responses_attribution_does_not_change_or_replace_metered_counters() {
        let limits = Limits {
            input: 100,
            output: 10,
            context: None,
        };
        let mut u = json!({"input_tokens":17,"output_tokens":3,"total_tokens":20,
            "input_tokens_details":{"cached_tokens":4,"cache_write_tokens":0,"cache_write_tokens_details":{}},
            "output_tokens_details":{"reasoning_tokens":1},"attribution":{"input_tokens":99}});
        let t = parse(&u, limits, 3).unwrap();
        assert_eq!((t.input, t.cached, t.output), (13, 4, 3));
        assert!(parse(&u, limits, 2).is_none());
        assert!(public_usage(&u, t).get("attribution").is_none());
        for (key, value) in [
            ("attribution", json!(5)),
            ("total_tokens", json!(19)),
            ("input_tokens", Value::Null),
            ("unknown_charge", json!(2)),
        ] {
            let saved = u.clone();
            u[key] = value;
            assert!(parse(&u, limits, 3).is_none());
            u = saved;
        }
    }

    #[test]
    fn embedding_usage_uses_provider_aliases_and_preserves_the_reported_total() {
        let tokens = embeddings(
            &json!({"prompt_tokens":0,"total_tokens":15,"input_tokens":"12",
            "output_tokens":2,"prompt_cache_hit_tokens":3,"cache_creation_input_tokens":1,
            "prompt_tokens_details":{"image_tokens":4},"input_tokens_details":{"image_tokens":1}}),
        )
        .unwrap();
        assert_eq!(
            (
                tokens.input,
                tokens.output,
                tokens.cached,
                tokens.writes.total,
                tokens.images.input
            ),
            (8, 2, 3, 1, 4)
        );
        assert_eq!(embeddings(&json!({"total_tokens":7})).unwrap().input, 7);
        assert_eq!(embeddings(&Value::Null).unwrap().input, 0);
        assert!(
            embeddings(&json!({"input_tokens":7,"prompt_tokens_details":{"image_tokens":8}}))
                .is_none()
        );
    }

    #[test]
    fn grok_image_hits_obey_explicit_cache_total_and_image_total() {
        let limits = Limits {
            input: 100,
            output: 10,
            context: None,
        };
        let mut usage = json!({"input_tokens":10,"output_tokens":1,
            "prompt_tokens_details":{"image_tokens":3,"cached_tokens_details":{"image_tokens":6,"text_tokens":1}}});
        for (read, expected_hits) in [(7, 3), (2, 2), (0, 0)] {
            if read != 7 {
                usage["input_tokens_details"]["cached_tokens"] = read.into();
            }
            let t = parse_input(&usage, limits, 1, true).unwrap();
            assert_eq!(
                (t.cached, t.images.input, t.images.cached),
                (read, 3, expected_hits)
            );
        }
        assert!(parse(&usage, limits, 1).is_none());
        usage["prompt_tokens_details"]["image_tokens"] = 11.into();
        assert!(parse_input(&usage, limits, 1, true).is_none());
    }
}
