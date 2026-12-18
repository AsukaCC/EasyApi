use super::*;
use serde_json::json;

impl Rule {
    fn quote(
        &self,
        tariff: Tariff,
        name: &str,
        tier: Option<ServiceTier>,
        effort: Option<&str>,
    ) -> Result<Quote> {
        self.group_price(
            TextModel {
                anthropic_ttl: false,
                image_rates: false,
                declared: false,
                tariff,
                name,
                catalog: Catalog::pinned(),
                long_context: true,
            },
            tier,
            effort,
        )
    }
    fn channel_quote(
        &self,
        tariff: Tariff,
        name: &str,
        tier: Option<ServiceTier>,
        effort: Option<&str>,
        at: i64,
        long_context: bool,
    ) -> Result<Quote> {
        self.channel_price(
            TextModel {
                anthropic_ttl: false,
                image_rates: false,
                declared: false,
                tariff,
                name,
                catalog: Catalog::pinned(),
                long_context,
            },
            tier,
            effort,
            at,
            long_context,
        )
    }
}

#[test]
fn exact_model_wins_across_platforms_then_first_wildcard() {
    let rules: Vec<Rule> = serde_json::from_value(json!([
        {"models":[" GPT-* "],"platform":"anthropic","input_price":1},
        {"models":["gpt-4*"],"input_price":2},
        {"models":["GPT-4.1"],"input_price":0},
        {"models":["CLAUDE-4.1*"],"input_price":3}
    ]))
    .unwrap();
    for (model, value) in [("gpt-4.1", 0), ("gpt-4-test", 1), ("claude-4-1-mini", 3)] {
        assert_eq!(
            matched(&rules, model).unwrap().units.input_price,
            Some(value.into())
        );
    }
    assert!(matched(&rules, "custom").is_none());
}

#[test]
fn quotes_keep_sub_wallet_precision_and_free_fast_uses_standard() {
    let rule: Rule = serde_json::from_str(r#"{"models":["*"],"input_price":0.00000000501,"cache_read_price":0,"cache_write_price":0.0000000123,"cache_write_12h_price":0}"#).unwrap();
    let t = Tariff::responses("gpt-4.1-mini").unwrap();
    let q = rule
        .quote(t, "gpt-4.1-mini", Some(ServiceTier::Priority), None)
        .ok()
        .unwrap();
    let tokens = TextTokens {
        images: Default::default(),
        input: 1,
        output: 1,
        cached: 20,
        writes: crate::personal_keys::gateway::CacheWrites {
            total: 3,
            short: 1,
            long: 2,
            ..Default::default()
        },
    };
    let (base, actual) = q.cost(tokens, 50_000_000, true).ok().unwrap();
    assert_eq!(base.text(), "0.00000282");
    assert_eq!(actual.text(), "0.00000081");
    let recovered: Quote = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
    assert_eq!(
        recovered
            .cost(tokens, 50_000_000, true)
            .ok()
            .unwrap()
            .1
            .text(),
        actual.text()
    );
}

#[test]
fn priority_without_catalog_buckets_and_short_write_fallback() {
    let t = Tariff::responses("gpt-5-codex").unwrap();
    let tokens = TextTokens {
        input: 1,
        output: 1,
        writes: crate::personal_keys::gateway::CacheWrites {
            total: 2,
            short: 0,
            long: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    for (rule, expected) in [
        (json!({"input_price":0}), "0.00002000"),
        (json!({"cache_write_price":0.000001}), "0.00001325"),
    ] {
        let rule: Rule = serde_json::from_value(rule).unwrap();
        let q = rule
            .quote(t, "gpt-5-codex", Some(ServiceTier::Priority), None)
            .ok()
            .unwrap();
        assert_eq!(
            q.cost(tokens, 100_000_000, false).ok().unwrap().0.text(),
            expected
        );
    }
}

#[test]
fn custom_long_context_uses_effective_write_buckets_and_ignores_group_token_intervals() {
    let rule: Rule = serde_json::from_value(json!({
        "input_price":0,"output_price":0,"cache_read_price":0,
        "cache_write_price":0.000001,"cache_write_12h_price":0.000003,"cache_write_1h_price":0.0001,
        "intervals":[{"min_tokens":0,"input_price":1}]
    }))
    .unwrap();
    let tariff = Tariff::responses("gpt-6-sol")
        .unwrap()
        .with_long_context(true);
    let quote = rule
        .quote(tariff, "gpt-6-sol", Some(ServiceTier::Priority), None)
        .ok()
        .unwrap();
    let mut t = TextTokens {
        input: 271998,
        writes: crate::personal_keys::gateway::CacheWrites {
            total: 2,
            short: 1,
            long: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        quote.cost(t, 100_000_000, false).ok().unwrap().1.text(),
        "0.00000500"
    );
    t.input += 1;
    assert!(quote.long_applied(t, 100_000_000));
    assert_eq!(
        quote.cost(t, 100_000_000, false).ok().unwrap().1.text(),
        "0.00001000"
    );
    t.writes.short = 0;
    t.writes.long = 0;
    assert_eq!(
        quote.cost(t, 100_000_000, false).ok().unwrap().1.text(),
        "0.00000400"
    );
    t.writes.total = 0;
    t.input = 272001;
    assert!(!quote.long_applied(t, 100_000_000));
}

#[test]
fn effort_multiplies_effective_and_free_fast_rates_before_wallet_rounding() {
    let rule: Rule = serde_json::from_str(
        r#"{"input_price":0.00000000501,"reasoning_effort_multipliers":{"high":2.125}}"#,
    )
    .unwrap();
    let tariff = Tariff::responses("gpt-4.1-mini").unwrap();
    let tokens = TextTokens {
        input: 1,
        output: 1,
        ..Default::default()
    };
    for (effort, base, paid) in [
        (Some("high"), "0.00000596", "0.00000171"),
        (Some("medium"), "0.00000281", "0.00000080"),
        (None, "0.00000281", "0.00000080"),
    ] {
        let q = rule
            .quote(tariff, "gpt-4.1-mini", Some(ServiceTier::Priority), effort)
            .ok()
            .unwrap();
        let (b, p) = q.cost(tokens, 50_000_000, true).ok().unwrap();
        assert_eq!((b.text(), p.text()), (base.to_owned(), paid.to_owned()));
        assert_eq!(
            q.reserve(1, 1, 50_000_000, true).ok().unwrap().text(),
            if effort == Some("high") {
                "0.00000181"
            } else {
                "0.00000085"
            }
        );
    }
}

#[test]
fn per_request_context_uses_first_matching_nonempty_tier_then_default() {
    let rule:Rule=serde_json::from_value(json!({
        "billing_mode":"per_request","per_request_price":0.25,"reasoning_effort_multipliers":{"high":1.5},
        "intervals":[{"min_tokens":0,"max_tokens":5},{"min_tokens":0,"max_tokens":2,"input_price":1},
          {"min_tokens":0,"max_tokens":5,"per_request_price":0.5},{"min_tokens":4,"max_tokens":7,"per_request_price":0},
          {"min_tokens":6,"per_request_price":1}]
    })).unwrap();
    let tariff = Tariff::responses("gpt-6-sol")
        .unwrap()
        .with_long_context(true);
    let quote = rule
        .quote(
            tariff,
            "gpt-6-sol",
            Some(ServiceTier::Priority),
            Some("high"),
        )
        .ok()
        .unwrap();
    for (context, base, paid) in [
        (0, "0.37500000", "0.18750000"),
        (2, "0.37500000", "0.18750000"),
        (5, "0.75000000", "0.37500000"),
        (7, "0.37500000", "0.18750000"),
        (272001, "1.50000000", "0.75000000"),
    ] {
        let t = TextTokens {
            cached: context,
            output: 10,
            ..Default::default()
        };
        let (b, p) = quote.cost(t, 50_000_000, true).ok().unwrap();
        assert_eq!((b.text(), p.text()), (base.to_owned(), paid.to_owned()));
        assert!(!quote.long_applied(t, 50_000_000));
        assert_eq!(
            quote.parts(t).unwrap(),
            [0.into(), 0.into(), 0.into(), 0.into(), 0.into()]
        );
    }
    assert_eq!(
        quote.reserve(1, 1, 50_000_000, true).ok().unwrap().text(),
        "0.75000000"
    );
}

#[test]
fn channel_time_rate_uses_local_half_open_period_and_freezes_in_quote() {
    use chrono::DateTime;
    let rule:Rule=serde_json::from_value(json!({
        "billing_mode":"token","input_price":1,"time_pricing":{"timezone":"Asia/Shanghai","periods":[
            {"start_time":"23:30","end_time":"00:00","multiplier":1.25}]}
    })).unwrap();
    let t = Tariff::responses("gpt-4.1-mini").unwrap();
    let usage = TextTokens {
        input: 1,
        ..Default::default()
    };
    for (utc, cost) in [
        ("2026-11-27T15:29:59Z", "1.00000000"),
        ("2026-11-27T15:30:00Z", "1.25000000"),
        ("2026-11-27T16:00:00Z", "1.00000000"),
    ] {
        let now = DateTime::parse_from_rfc3339(utc).unwrap().timestamp();
        let q = rule
            .channel_quote(t, "gpt-4.1-mini", None, None, now, true)
            .ok()
            .unwrap();
        let restored: Quote = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert_eq!(
            restored
                .cost(usage, 100_000_000, false)
                .ok()
                .unwrap()
                .0
                .text(),
            cost
        );
    }
}

#[test]
fn channel_context_tiers_count_cache_and_use_catalog_in_gaps() {
    let rule: Rule = serde_json::from_value(
        json!({"billing_mode":"token","input_price":99,"reasoning_effort_multipliers":{"high":3},
      "intervals":[{"min_tokens":10,"max_tokens":20,"input_price":2,"cache_read_price":1},
                   {"min_tokens":0,"max_tokens":5,"output_price":4}]}),
    )
    .unwrap();
    let tariff = Tariff::responses("gpt-4.1-mini").unwrap();
    let quote = |enabled| {
        rule.channel_quote(tariff, "gpt-4.1-mini", None, Some("high"), 0, enabled)
            .ok()
            .unwrap()
    };
    let encoded = serde_json::to_string(&quote(true)).unwrap();
    let restored: Quote = serde_json::from_str(&encoded).unwrap();
    let counts = |n| TextTokens {
        images: Default::default(),
        input: n,
        output: 1,
        cached: 2,
        writes: super::super::CacheWrites {
            total: 3,
            ..Default::default()
        },
    };
    // At 10 the second tier hasn't started. Parent reasoning applies to the catalog fallback.
    assert_eq!(
        restored
            .cost(counts(5), 100_000_000, false)
            .ok()
            .unwrap()
            .0
            .text(),
        "0.00001140"
    );
    for (n, expected) in [(0, "4.00000000"), (6, "14.00000000"), (15, "32.00000000")] {
        assert_eq!(
            restored
                .cost(counts(n), 100_000_000, false)
                .ok()
                .unwrap()
                .0
                .text(),
            expected
        );
    }
    assert_eq!(
        quote(false)
            .cost(counts(15), 100_000_000, false)
            .ok()
            .unwrap()
            .0
            .text(),
        "4.00000000"
    );
    // Inside (10,20] even 20 ordinary input tokens cost at most 40.
    assert_eq!(
        restored
            .reserve(23, 1, 100_000_000, false)
            .ok()
            .unwrap()
            .text(),
        "40.00000000"
    );
    assert!(!restored.long_applied(counts(15), 100_000_000));
}

#[test]
fn empty_channel_bands_keep_the_flat_price() {
    let rule: Rule = serde_json::from_value(json!({
        "billing_mode": "token",
        "input_price": 2,
        "intervals": [{"min_tokens": 0, "max_tokens": 10}]
    }))
    .unwrap();
    for enabled in [false, true] {
        let quote = rule
            .channel_quote(
                Tariff::responses("gpt-4.1-mini").unwrap(),
                "gpt-4.1-mini",
                None,
                None,
                0,
                enabled,
            )
            .ok()
            .unwrap();
        let tokens = TextTokens {
            input: 3,
            ..Default::default()
        };
        assert_eq!(quote.base_decimal(tokens), Decimal::from(6));
    }
}

#[test]
fn interval_cache_prices_respect_priority_ttl_override_and_time_window() {
    let rule:Rule=serde_json::from_value(json!({"billing_mode":"token",
      "time_pricing":{"timezone":"UTC","periods":[{"start_time":"00:00","end_time":"01:00","multiplier":1.25}]},
      "intervals":[{"min_tokens":0,"input_price":2,"cache_write_price":3,"cache_write_12h_price":7,"cache_write_1h_price":4}]})).unwrap();
    let tariff = Tariff::responses("gpt-6-sol")
        .unwrap()
        .with_long_context(true);
    let q = rule
        .channel_quote(
            tariff,
            "gpt-6-sol",
            Some(ServiceTier::Priority),
            None,
            0,
            true,
        )
        .ok()
        .unwrap();
    let tokens = TextTokens {
        input: 272001,
        writes: super::super::CacheWrites {
            short: 1,
            long: 1,
            total: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    let parts = q.parts(tokens).unwrap();
    assert_eq!(parts[3].as_f64(), Some(16.25)); // (6 + 7) × 1.25
    assert!(!q.long_applied(tokens, 100_000_000));
    let unknown = TextTokens {
        writes: super::super::CacheWrites {
            total: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(q.parts(unknown).unwrap()[3].as_f64(), Some(7.5)); // 5m bucket at 3
}

#[test]
fn haiku_channel_intervals_use_normalized_cache_and_catalog_gaps() {
    let model = "claude-haiku-4-5";
    let rule: Rule = serde_json::from_value(json!({"intervals":[{"min_tokens":5,"max_tokens":6,
        "cache_write_price":0.000003,"cache_write_1h_price":0.000007}]}))
    .unwrap();
    let cache = super::super::HaikuCache {
        haiku_read: 1,
        haiku_create: 4,
        haiku_5m: 3,
        haiku_1h: 3,
    };
    let tokens = cache.text_tokens(1, 1);
    for (enabled, input, expected) in [
        (true, 1, "0.00002000"),
        (true, 2, "0.00001360"),
        (false, 2, "0.00002000"),
    ] {
        let q = rule
            .channel_quote(Tariff::Messages, model, None, None, 0, enabled)
            .ok()
            .unwrap();
        let actual = q
            .cost(TextTokens { input, ..tokens }, 100_000_000, false)
            .ok()
            .unwrap()
            .1;
        assert_eq!(actual.text(), expected);
    }
}

#[test]
fn unlisted_alias_token_cards_use_their_own_units_and_empty_catalog_gaps() {
    let tokens = TextTokens {
        input: 6,
        output: 3,
        cached: 2,
        ..Default::default()
    };
    let flat: Rule = serde_json::from_value(json!({"input_price":0.000002,
        "reasoning_effort_multipliers":{"high":2}}))
    .unwrap();
    let ladder: Rule = serde_json::from_value(json!({"input_price":11,
        "intervals":[{"min_tokens":7,"max_tokens":8,"output_price":0.000003}]}))
    .unwrap();
    for wire in [Tariff::responses("gpt-6.2-sol").unwrap(), Tariff::Messages] {
        let quote = flat
            .quote(wire, "team/published", None, Some("high"))
            .ok()
            .unwrap();
        assert_eq!(
            quote
                .cost(tokens, 100_000_000, false)
                .ok()
                .unwrap()
                .0
                .text(),
            "0.00002400"
        );
        let quote = ladder
            .channel_quote(wire, "team/published", None, None, 0, true)
            .ok()
            .unwrap();
        let restored: Quote = serde_json::from_slice(&serde_json::to_vec(&quote).unwrap()).unwrap();
        for (input, expected) in [(5, "0.00000000"), (6, "0.00000900"), (7, "0.00000000")] {
            assert_eq!(
                restored
                    .cost(TextTokens { input, ..tokens }, 100_000_000, false)
                    .ok()
                    .unwrap()
                    .0
                    .text(),
                expected
            );
        }
        assert_eq!(
            restored
                .reserve(10, 3, 100_000_000, false)
                .ok()
                .unwrap()
                .text(),
            "0.00000900"
        );
    }
    let wire = Tariff::responses("gpt-6.2-sol").unwrap();
    let quoted = flat
        .quote(wire, "published", Some(ServiceTier::Ultrafast), None)
        .ok()
        .unwrap();
    assert_eq!(
        quoted
            .cost(tokens, 100_000_000, false)
            .ok()
            .unwrap()
            .0
            .text(),
        "0.00002400"
    );
    // Both names have published base rates. Neither may be treated as an unpriced alias.
    for name in [
        "vendor/o3-mini",
        "models/o3-mini-20250131",
        "claude-sonnet-4",
        "grok",
        "xai/composer-2027",
    ] {
        assert!(flat.quote(wire, name, None, None).is_err());
    }
}

#[test]
fn requested_price_can_use_a_provider_prefixed_catalog_entry() {
    let requested = "tenant/GPT-4.1-MINI";
    assert_eq!(Tariff::responses_price_id(requested), Some("gpt-4.1-mini"));
    assert_eq!(Tariff::responses_price_id("tenant/published"), None);
    let rule: Rule = serde_json::from_value(json!({"input_price":0})).unwrap();
    let wire = Tariff::responses("gpt-4.1-mini").unwrap();
    let tokens = TextTokens {
        input: 3,
        output: 2,
        ..Default::default()
    };
    let anthropic = rule
        .quote(Tariff::Messages, "models/CLAUDE-HAIKU-4-5", None, None)
        .ok()
        .unwrap();
    assert_eq!(
        anthropic
            .cost(tokens, 100_000_000, false)
            .ok()
            .unwrap()
            .0
            .text(),
        "0.00001000"
    );
    let q = rule.quote(wire, requested, None, None).ok().unwrap();
    assert_eq!(
        q.cost(tokens, 100_000_000, false).ok().unwrap().0.text(),
        "0.00000320"
    );
}

#[test]
fn haiku_catalog_snapshots_cover_ungrouped_calls_sparse_cards_and_interval_gaps() {
    let prices = serde_json::from_value(json!({
        "claude-haiku-4-5":{"input_cost_per_token":2,"output_cost_per_token":3,
            "cache_read_input_token_cost":4,"cache_creation_input_token_cost":5,
            "cache_creation_input_token_cost_above_1hr":7,
            "long_context_input_token_threshold":8,"long_context_input_cost_multiplier":2,
            "long_context_output_cost_multiplier":3}
    }))
    .unwrap();
    let catalog = crate::model_channels::Catalog::from_test_rows(&prices);
    let model = TextModel {
        anthropic_ttl: false,
        image_rates: false,
        declared: false,
        tariff: Tariff::Messages,
        name: "claude-haiku-4-5",
        catalog: &catalog,
        long_context: true,
    };
    let tokens = super::super::HaikuCache {
        haiku_read: 2,
        haiku_create: 3,
        haiku_1h: 1,
        haiku_5m: 2,
    }
    .text_tokens(4, 1);
    let q = model.catalog_quote(None, 0, None).ok().unwrap();
    let restored: Quote = serde_json::from_slice(&serde_json::to_vec(&q).unwrap()).unwrap();
    assert_eq!(restored.base_decimal(tokens), Decimal::from(75));
    assert!(restored.long_applied(tokens, 100_000_000));
    assert_eq!(
        restored.base_decimal(TextTokens { input: 3, ..tokens }),
        Decimal::from(34)
    );
    let rule: Rule =
        serde_json::from_value(json!({"input_price":0,"cache_write_price":6})).unwrap();
    assert_eq!(
        rule.group_price(model, None, None)
            .ok()
            .unwrap()
            .base_decimal(tokens),
        Decimal::from(61)
    );
    let ladder: Rule = serde_json::from_value(
        json!({"intervals":[{"min_tokens":0,"max_tokens":5,"input_price":1}]}),
    )
    .unwrap();
    assert_eq!(
        ladder
            .channel_price(model, None, None, 0, true)
            .ok()
            .unwrap()
            .base_decimal(tokens),
        Decimal::from(36)
    );
}

#[test]
fn instance_alias_uses_lowest_derived_tier_and_keeps_free_fields() {
    let catalog = Catalog::from_test_rows(&serde_json::from_value(json!({
        "team/custom":{"litellm_provider":"xai","input_cost_per_token":2,"output_cost_per_token":4,
            "input_cost_per_token_above_1k_tokens":1,"output_cost_per_token_above_1k_tokens":8,
            "input_cost_per_token_above_2k_tokens":999},
        "team/flat":{"input_cost_per_token":0,"output_cost_per_token":4,
            "output_cost_per_token_above_1k_tokens":8,"long_context_input_token_threshold":0}
    })).unwrap());
    let model = TextModel {
        anthropic_ttl: false,
        image_rates: false,
        declared: false,
        name: "team/custom",
        tariff: Tariff::Messages,
        catalog: &catalog,
        long_context: true,
    };
    let quote = model.catalog_quote(None, 0, None).ok().unwrap();
    let counts = |input| TextTokens {
        input,
        output: 1,
        ..Default::default()
    };
    assert_eq!(quote.base_decimal(counts(999)), Decimal::from(2002));
    assert_eq!(quote.base_decimal(counts(1000)), Decimal::from(1008));
    assert!(!quote.long_applied(counts(1000), 100_000_000));
    assert_eq!(
        quote
            .reserve(1001, 1, 100_000_000, false)
            .ok()
            .unwrap()
            .text(),
        "2002.00000000"
    );
    let flat = TextModel {
        name: "team/flat",
        ..model
    }
    .catalog_quote(None, 0, None)
    .ok()
    .unwrap();
    assert_eq!(flat.base_decimal(counts(1001)), Decimal::from(4));
    let disabled = TextModel {
        long_context: false,
        ..model
    }
    .catalog_quote(None, 0, None)
    .ok()
    .unwrap();
    assert_eq!(disabled.base_decimal(counts(1001)), Decimal::from(2006));
}

#[test]
fn responses_instance_quote_freezes_sparse_priority_and_write_buckets() {
    let catalog = Catalog::from_test_rows(
        &serde_json::from_value(json!({
            "gpt-4.1-mini":{"input_cost_per_token":2,"output_cost_per_token":3,
                "cache_read_input_token_cost":1,"cache_creation_input_token_cost":4,
                "output_cost_per_token_priority":9,"cache_creation_input_token_cost_priority":6,
                "long_context_input_token_threshold":4,"long_context_input_cost_multiplier":2}
        }))
        .unwrap(),
    );
    let model = TextModel {
        anthropic_ttl: false,
        image_rates: false,
        declared: false,
        tariff: Tariff::responses("gpt-4.1-mini").unwrap(),
        name: "gpt-4.1-mini",
        catalog: &catalog,
        long_context: true,
    };
    let tokens = TextTokens {
        images: Default::default(),
        input: 2,
        output: 1,
        cached: 1,
        writes: super::super::CacheWrites {
            total: 2,
            short: 1,
            long: 1,
            ..Default::default()
        },
    };
    let q = model
        .catalog_quote(Some(ServiceTier::Priority), 0, None)
        .ok()
        .unwrap();
    let frozen: Quote = serde_json::from_slice(&serde_json::to_vec(&q).unwrap()).unwrap();
    assert_eq!(frozen.base_decimal(tokens), Decimal::from(43));
    assert_eq!(
        frozen
            .cost(tokens, 100_000_000, true)
            .ok()
            .unwrap()
            .1
            .text(),
        "29.00000000"
    );
    let rule: Rule =
        serde_json::from_value(json!({"input_price":0,"cache_write_12h_price":7})).unwrap();
    let custom = rule
        .group_price(model, Some(ServiceTier::Priority), None)
        .ok()
        .unwrap();
    assert_eq!(custom.base_decimal(tokens), Decimal::from(37));
}

#[test]
fn priority_zero_write_uses_the_model_specific_catalog_policy() {
    for (name, expected_write) in [("gpt-6-sol", 0), ("gpt-6-luna", 0), ("gpt-6.2-sol", 7)] {
        let catalog = Catalog::from_test_rows(
            &serde_json::from_value(json!({
                (name): {"input_cost_per_token":2, "cache_creation_input_token_cost":0,
                    "cache_creation_input_token_cost_priority":7}
            }))
            .unwrap(),
        );
        let model = TextModel {
            anthropic_ttl: false,
            image_rates: false,
            declared: false,
            name,
            tariff: Tariff::responses(name).unwrap(),
            catalog: &catalog,
            long_context: true,
        };
        let q = model
            .catalog_quote(Some(ServiceTier::Priority), 0, None)
            .ok()
            .unwrap();
        let t = TextTokens {
            writes: super::super::CacheWrites {
                total: 1,
                short: 1,
                long: 0,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(q.base_decimal(t), Decimal::from(expected_write), "{name}");
    }
}

#[test]
fn premium_catalog_fallback_and_promotion_keep_their_own_thresholds() {
    let catalog = Catalog::from_test_rows(
        &serde_json::from_value(json!({
            "gpt-6.2-sol": {"input_cost_per_token":1,"output_cost_per_token":2}
        }))
        .unwrap(),
    );
    let t = TextTokens {
        input: 272_001,
        ..Default::default()
    };
    for name in ["gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna"] {
        let model = TextModel {
            anthropic_ttl: false,
            image_rates: false,
            declared: false,
            name,
            tariff: Tariff::responses(name).unwrap(),
            catalog: &catalog,
            long_context: true,
        };
        assert!(
            !model
                .catalog_quote(None, 0, None)
                .ok()
                .unwrap()
                .long_applied(t, 100_000_000)
        );
        assert!(
            TextModel {
                catalog: Catalog::pinned(),
                ..model
            }
            .catalog_quote(None, 0, None)
            .ok()
            .unwrap()
            .long_applied(t, 100_000_000)
        );
    }
    let tier = Some(ServiceTier::Ultrafast);
    let name = "gpt-6.2-sol";
    for (at, expected) in [(1_803_887_999, 9), (1_803_888_000, 18)] {
        let model = TextModel {
            anthropic_ttl: false,
            image_rates: false,
            declared: false,
            name,
            tariff: Tariff::responses(name).unwrap().at_request_time(at, tier),
            catalog: &catalog,
            long_context: false,
        };
        let tokens = TextTokens {
            input: 1,
            output: 1,
            ..Default::default()
        };
        assert_eq!(
            model
                .catalog_quote(tier, at, None)
                .ok()
                .unwrap()
                .base_decimal(tokens),
            Decimal::from(expected)
        );
    }
}

#[test]
fn response_price_comparison_precedes_wallet_rounding() {
    let quote = |price: &str| {
        let rule: Rule = serde_json::from_str(&format!(
            r#"{{"billing_mode":"per_request","per_request_price":{price}}}"#
        ))
        .unwrap();
        rule.quote(Tariff::Messages, "fixture", None, None)
            .ok()
            .unwrap()
    };
    let baseline = quote("0.0001");
    let t = TextTokens::default();
    for (price, allowed) in [
        ("0", false),
        ("0.000000001", true),
        ("0.00000001", true),
        ("0.0001", true),
        ("0.000100000001", true),
        ("0.000100000002", false),
    ] {
        assert_eq!(
            baseline.permits_response_quote(&quote(price), t),
            allowed,
            "{price}"
        );
    }
    assert!(quote("0").permits_response_quote(&quote("0"), t));
}

#[test]
fn declared_deepseek_quote_freezes_peak_units_only_for_catalog_pricing() {
    let friday = chrono::DateTime::parse_from_rfc3339("2026-11-27T01:00:00Z")
        .unwrap()
        .timestamp();
    let t = TextTokens {
        input: 100,
        output: 10,
        cached: 20,
        ..Default::default()
    };
    for tariff in [Tariff::Messages, Tariff::responses("gpt-4.1-mini").unwrap()] {
        let model = TextModel {
            tariff,
            name: "deepseek-v4-flash",
            catalog: Catalog::pinned(),
            anthropic_ttl: false,
            image_rates: false,
            declared: true,
            long_context: true,
        };
        let peak = model.catalog_quote(None, friday, None).ok().unwrap();
        let frozen: Quote = serde_json::from_str(&serde_json::to_string(&peak).unwrap()).unwrap();
        let base = |quote: Quote| quote.base_decimal(t);
        assert_eq!(base(frozen), Decimal::new(5748.into(), 8));
        assert_eq!(
            base(model.catalog_quote(None, friday - 1, None).ok().unwrap()),
            Decimal::new(2874.into(), 8)
        );
        let card: Rule =
            serde_json::from_value(json!({"billing_mode":"token","output_price":0.000001}))
                .unwrap();
        // Explicit output price; missing input/read inherit off-peak units for the entire day.
        for quote in [
            card.group_price(model, None, None),
            card.channel_price(model, None, None, friday, true),
        ] {
            assert_eq!(base(quote.ok().unwrap()), Decimal::new(3214.into(), 8));
        }
    }
}

#[test]
fn fable_max_effort_is_resolved_for_each_token_price_source() {
    let model = TextModel {
        anthropic_ttl: false,
        image_rates: false,
        declared: true,
        name: "claude-fable-5-1",
        tariff: Tariff::Messages,
        catalog: Catalog::pinned(),
        long_context: true,
    };
    let count = |n| TextTokens {
        input: n,
        ..Default::default()
    };
    let quote = model.catalog_quote(None, 0, Some("max")).ok().unwrap();
    let frozen: Quote = serde_json::from_str(&serde_json::to_string(&quote).unwrap()).unwrap();
    assert_eq!(frozen.base_decimal(count(1)), Decimal::new(3.into(), 5));
    let card: Rule = serde_json::from_value(json!({"models":[model.name],
        "reasoning_effort_multipliers":{"max":2},
        "intervals":[{"min_tokens":0,"max_tokens":1,"input_price":0.0001}]}))
    .unwrap();
    let channel = card
        .channel_price(model, None, Some("max"), 0, true)
        .ok()
        .unwrap();
    assert_eq!(channel.base_decimal(count(1)), Decimal::new(3.into(), 4));
    assert_eq!(channel.base_decimal(count(2)), Decimal::new(4.into(), 5));
    let first = card
        .channel_price(model, None, Some("max"), 0, false)
        .ok()
        .unwrap();
    assert_eq!(first.base_decimal(count(2)), Decimal::new(6.into(), 4));
    let request_card: Rule =
        serde_json::from_value(json!({"billing_mode":"per_request","per_request_price":0.01}))
            .unwrap();
    let request = request_card
        .group_price(model, None, Some("max"))
        .ok()
        .unwrap();
    assert_eq!(request.base_decimal(count(1)), Decimal::new(1.into(), 2));
    for name in [
        "Claude-Fable5.1",
        "vendor/FABLE51-preview",
        "fable-5.1-20260101",
    ] {
        assert!(fable_51(name));
    }
    for name in ["claude-fable-5-10", "fable510", "claude-fable-5-2"] {
        assert!(!fable_51(name));
    }
}

#[test]
fn messages_chat_hour_price_uses_capped_provider_counts_after_quote_recovery() {
    let rule: Rule = serde_json::from_value(json!({"models":["*"],"cache_write_price":3,"cache_write_1h_price":7,"cache_write_12h_price":11})).unwrap();
    let model = TextModel {
        image_rates: false,
        declared: false,
        anthropic_ttl: true,
        name: "minimax-m3",
        tariff: Tariff::responses("minimax-m3").unwrap(),
        catalog: Catalog::pinned(),
        long_context: false,
    };
    let quote = rule.group_price(model, None, None).ok().unwrap();
    let restored: Quote = serde_json::from_str(&serde_json::to_string(&quote).unwrap()).unwrap();
    let writes = super::super::CacheWrites {
        total: 4,
        five_minute: 2,
        one_hour: 6,
        ..Default::default()
    };
    let tokens = TextTokens {
        writes,
        ..Default::default()
    };
    assert_eq!(restored.base_decimal(tokens), Decimal::from(24));
}

#[test]
fn grok_image_input_and_cache_use_frozen_group_rates() {
    let model = TextModel {
        tariff: Tariff::responses("grok-4.7").unwrap(),
        name: "grok-4.7",
        catalog: Catalog::pinned(),
        declared: false,
        anthropic_ttl: false,
        image_rates: true,
        long_context: false,
    };
    let tokens = TextTokens {
        input: 7,
        output: 2,
        cached: 3,
        images: crate::personal_keys::gateway::ImageTokens {
            generated: 0,
            input: 6,
            cached: 2,
        },
        ..Default::default()
    };
    let rule: Rule = serde_json::from_value(
        json!({"input_price":2,"output_price":5,"cache_read_price":1,
        "image_input_price":7,"image_cache_read_price":3}),
    )
    .unwrap();
    let quote = rule.group_price(model, None, None).ok().unwrap();
    let recovered: Quote = serde_json::from_str(&serde_json::to_string(&quote).unwrap()).unwrap();
    assert_eq!(
        recovered.parts(tokens).unwrap(),
        [6.into(), 10.into(), 7.into(), 0.into(), 28.into()]
    );
    assert_eq!(recovered.base_decimal(tokens), Decimal::from(51));
}

#[test]
fn standalone_search_freezes_one_group_price_even_with_zero_tokens() {
    for (value, units) in [
        ("null", 1_000_000),
        ("-1", 1_000_000),
        ("0", 0),
        ("0.00500001", 500_001),
    ] {
        let config = format!(r#"{{"web_search_price_per_call":{value}}}"#);
        let quote = Quote::alpha_search(Some(&config), None).ok().unwrap();
        let retry = Quote::alpha_search(Some(r#"{"web_search_price_per_call":9}"#), Some(&quote))
            .ok()
            .unwrap();
        let stored: Quote = serde_json::from_slice(&serde_json::to_vec(&retry).unwrap()).unwrap();
        let (base, charged) = stored
            .cost(TextTokens::default(), 200_000_000, false)
            .ok()
            .unwrap();
        assert_eq!(stored.mode(), "per_request");
        assert_eq!((base.units(), charged.units()), (units, units * 2));
    }
}

#[test]
fn antigravity_messages_split_image_output_and_reserve_the_larger_rate() {
    let model = TextModel {
        name: "claude-haiku-4-5",
        tariff: Tariff::Messages,
        catalog: Catalog::pinned(),
        declared: false,
        anthropic_ttl: true,
        image_rates: true,
        long_context: true,
    };
    let mut fields = json!({"models":["*"], "output_price": 2});
    for (price, expected_image, hold) in [(None, 0, 20), (Some(5), 15, 50)] {
        if let Some(price) = price {
            fields["image_output_price"] = price.into();
        }
        let rule: Rule = serde_json::from_value(fields.clone()).unwrap();
        let quote = rule.channel_price(model, None, None, 0, true).ok().unwrap();
        // Settlement reconstructs the price from the persisted snapshot.
        let frozen: Quote = serde_json::from_slice(&serde_json::to_vec(&quote).unwrap()).unwrap();
        let tokens = TextTokens {
            output: 10,
            images: crate::personal_keys::gateway::ImageTokens {
                generated: 3,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(
            frozen.output_parts(tokens).unwrap(),
            [14.into(), expected_image.into()]
        );
        assert_eq!(
            frozen.base_decimal(tokens),
            Decimal::from(14 + expected_image)
        );
        assert_eq!(
            frozen
                .reserve(0, 10, 100_000_000, false)
                .ok()
                .unwrap()
                .units(),
            i128::from(hold) * 100_000_000
        );
    }
}
