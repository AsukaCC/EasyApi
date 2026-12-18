//! Immutable native text tariffs. Inputs are uncached tokens; cache reads are a separate bucket.
pub(super) mod account_stats;
pub(crate) mod group;
mod request;
use super::{Error, Result, ServiceTier};
use crate::wallet::Amount;

#[derive(Default, Debug, PartialEq, Eq, sqlx::FromRow, serde::Serialize)]
pub(crate) struct HaikuCache {
    pub haiku_read: i64,
    pub haiku_create: i64,
    pub haiku_5m: i64,
    pub haiku_1h: i64,
}
impl HaikuCache {
    fn write_buckets(&self) -> (i128, i128) {
        normalized_writes(
            self.haiku_create.into(),
            self.haiku_5m.into(),
            self.haiku_1h.into(),
        )
    }
    pub(crate) fn text_tokens(&self, input: u64, output: u64) -> TextTokens {
        // The wire model bounds persisted TTL counts before conversion.
        let (short, long) = self.write_buckets();
        TextTokens {
            images: Default::default(),
            input,
            output,
            cached: self.haiku_read as u64,
            writes: CacheWrites {
                total: self.haiku_create as u32,
                short: short as u32,
                long: long as u32,
                ..Default::default()
            },
        }
    }
    pub(crate) fn costs(&self) -> (i128, i128) {
        let (short, long) = self.write_buckets();
        (i128::from(self.haiku_read) * 10, short * 125 + long * 200)
    }
    pub(super) fn cost(&self, input: u64, output: u64, rate: i64) -> Result<(Amount, Amount)> {
        let (i, o, _) = Tariff::Messages.parts_e10(input, output, 0, None);
        let (read, write) = self.costs();
        let total = i + o + 100 * (read + write);
        scaled_e10(total, total, rate)
    }
}

fn normalized_writes(total: i128, short: i128, long: i128) -> (i128, i128) {
    let details = short + long;
    // Split an over-reported breakdown proportionally, rounding the short share first.
    let long = if details > total {
        total - (total * short + details / 2) / details
    } else {
        long
    };
    (total - long, long)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, sqlx::FromRow)]
pub(crate) struct CacheWrites {
    #[sqlx(rename = "responses_write")]
    pub total: u32,
    #[sqlx(rename = "responses_write_30m")]
    pub short: u32,
    #[sqlx(rename = "responses_write_12h")]
    pub long: u32,
    #[serde(skip_serializing_if = "num_traits::Zero::is_zero")]
    #[sqlx(rename = "chat_write_5m")]
    pub five_minute: u32,
    #[serde(skip_serializing_if = "num_traits::Zero::is_zero")]
    #[sqlx(rename = "chat_write_1h")]
    pub one_hour: u32,
}
impl CacheWrites {
    fn anthropic_buckets(self) -> (i128, i128) {
        normalized_writes(
            self.total.into(),
            self.five_minute.into(),
            self.one_hour.into(),
        )
    }
}
#[derive(Debug, Default, Clone, Copy, sqlx::FromRow)]
pub(crate) struct ImageTokens {
    #[sqlx(rename = "image_input_tokens")]
    pub input: u32,
    #[sqlx(default, rename = "gemini_image_output")]
    pub generated: u32,
    #[sqlx(rename = "image_cached_tokens")]
    pub cached: u32,
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct TextTokens {
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub writes: CacheWrites,
    pub images: ImageTokens,
}
impl TextTokens {
    pub(super) fn checked_add(self, other: Self) -> Option<Self> {
        let a = self.writes;
        let b = other.writes;
        Some(Self {
            input: self.input.checked_add(other.input)?,
            cached: self.cached.checked_add(other.cached)?,
            output: self.output.checked_add(other.output)?,
            images: ImageTokens {
                generated: self.images.generated.checked_add(other.images.generated)?,
                input: self.images.input.checked_add(other.images.input)?,
                cached: self.images.cached.checked_add(other.images.cached)?,
            },
            writes: CacheWrites {
                total: a.total.checked_add(b.total)?,
                short: a.short.checked_add(b.short)?,
                long: a.long.checked_add(b.long)?,
                five_minute: a.five_minute.checked_add(b.five_minute)?,
                one_hour: a.one_hour.checked_add(b.one_hour)?,
            },
        })
    }
    pub(crate) fn uncached_images(self) -> u64 {
        u64::from(self.images.input.saturating_sub(self.images.cached)).min(self.input)
    }
    pub(crate) fn full_input(self) -> u64 {
        self.input
            .saturating_add(self.cached)
            .saturating_add(u64::from(self.writes.total))
    }
    pub(crate) fn parts(
        self,
        tariff: Tariff,
        tier: Option<ServiceTier>,
    ) -> (i128, i128, i128, i128) {
        let (i, o, c) = tariff.unit_prices(self.full_input(), tier);
        let w = if tariff.has_write_premium() {
            // The short rate is 1.25 times input and the 12h rate is 2.5 times input.
            // Tokens without exhaustive TTL details retain the short rate.
            (i128::from(self.writes.total) + i128::from(self.writes.long)) * i * 5 / 4
        } else {
            0
        };
        (
            i128::from(self.input) * i,
            i128::from(self.output) * o,
            i128::from(self.cached) * c,
            w,
        )
    }
    pub(super) fn cost(
        self,
        tariff: Tariff,
        rate: i64,
        tier: Option<ServiceTier>,
        priority_at_standard: bool,
    ) -> Result<(Amount, Amount)> {
        if (tariff == Tariff::Messages
            && (self.cached != 0 || self.writes.total != 0 || tier.is_some()))
            || (priority_at_standard && tier != Some(ServiceTier::Priority))
        {
            return Err(Error::storage());
        }
        let sum = |tier| {
            let (i, o, c, w) = self.parts(tariff, tier);
            i + o + c + w
        };
        let total = sum(tier);
        scaled_e10(
            total,
            if priority_at_standard {
                sum(None)
            } else {
                total
            },
            rate,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Limits {
    pub input: u64,
    pub output: u64,
    pub(super) context: Option<u64>,
}
impl Limits {
    pub fn contains(self, input: u64, output: u64) -> bool {
        input <= self.input
            && output <= self.output
            && self.context.is_none_or(|limit| input + output <= limit)
    }

    pub fn output_cap(self, requested: Option<u64>) -> Option<u64> {
        let n = requested.unwrap_or(self.output);
        (1..=self.output).contains(&n).then_some(n)
    }
}
const GPT41: Limits = Limits {
    input: 1_047_576,
    output: 32_768,
    context: None,
};
const CODEX: Limits = Limits {
    input: 272_000,
    output: 128_000,
    context: None,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TextPrice {
    models: &'static [&'static str],
    version: Option<&'static str>,
    long_context_version: Option<&'static str>,
    standard: (i128, i128, i128),
    priority: (i128, i128, i128),
    ultrafast_multiplier: i128,
    write_premium: bool,
    limits: Limits,
}

const GPT62_ASTRA: TextPrice = TextPrice {
    models: &["gpt-6.2-astra"],
    version: Some("gpt-6.2-astra-v1"),
    long_context_version: Some("gpt-6.2-astra-long-v1"),
    write_premium: true,
    standard: (80000, 400000, 4000),
    priority: (160000, 800000, 8000),
    ultrafast_multiplier: 6,
    limits: Limits {
        input: 922000,
        output: 128_000,
        context: None,
    },
};
const GPT63_ASTRA: TextPrice = TextPrice {
    models: &["gpt-6.3-astra"],
    version: Some("gpt-6.3-astra-v1"),
    long_context_version: Some("gpt-6.3-astra-long-v1"),
    ..GPT62_ASTRA
};
const GPT62_SOL: TextPrice = TextPrice {
    models: &["gpt-6.2-sol"],
    version: Some("gpt-6.2-sol-v1"),
    long_context_version: Some("gpt-6.2-sol-long-v1"),
    write_premium: true,
    standard: (20000, 100000, 1000),
    priority: (40000, 200000, 2000),
    ultrafast_multiplier: 6,
    limits: Limits {
        input: 922000,
        output: 128_000,
        context: None,
    },
};
const PROMOTIONS: &[TextPrice] = &[
    TextPrice {
        version: Some("gpt-6.3-astra-promo-v1"),
        long_context_version: Some("gpt-6.3-astra-long-promo-v1"),
        ultrafast_multiplier: 3,
        ..GPT63_ASTRA
    },
    TextPrice {
        version: Some("gpt-6.2-astra-promo-v1"),
        long_context_version: Some("gpt-6.2-astra-long-promo-v1"),
        ultrafast_multiplier: 3,
        ..GPT62_ASTRA
    },
    TextPrice {
        version: Some("gpt-6.2-sol-promo-v1"),
        long_context_version: Some("gpt-6.2-sol-long-promo-v1"),
        ultrafast_multiplier: 3,
        ..GPT62_SOL
    },
];
// 2027-03-01 08:00:00 UTC, the first instant billed at the regular price.
const GPT62_PROMOTION_END: i64 = 1_803_888_000;

// Immutable USD per token in 1e-10 units (input, output, cache read).
// Date-specific prices precede the historical cards that also accepted these aliases.
const DEEPSEEK_LIMITS: Limits = Limits {
    input: 1_000_000,
    output: 384_000,
    context: Some(1_000_000),
};
const GLM_53: TextPrice = TextPrice {
    models: &["glm-5.3", "glm-5.3-flash"],
    version: Some("glm-5.3-text-v1"),
    long_context_version: None,
    standard: (10_000, 32_000, 2_000),
    priority: (10_000, 32_000, 2_000),
    ultrafast_multiplier: 1,
    write_premium: false,
    limits: Limits {
        input: 1_000_000,
        output: 131_072,
        context: Some(1_000_000),
    },
};
const GLM_52: TextPrice = TextPrice {
    models: &["glm-5.2"],
    version: Some("glm-5.2-text-v1"),
    standard: (14_000, 44_000, 2_600),
    priority: (14_000, 44_000, 2_600),
    ..GLM_53
};
const MINIMAX_M27: TextPrice = TextPrice {
    models: &["minimax-m2.7", "MiniMax-M2.7"],
    version: Some("minimax-m2.7-text-v1"),
    standard: (3_000, 12_000, 600),
    priority: (3_000, 12_000, 600),
    long_context_version: None,
    ultrafast_multiplier: 1,
    write_premium: false,
    limits: Limits {
        input: 204_800,
        output: 131_072,
        context: Some(204_800),
    },
};
const fn provider_text(
    models: &'static [&'static str],
    version: &'static str,
    rates: (i128, i128, i128),
    context: u64,
    output: u64,
) -> TextPrice {
    TextPrice {
        models,
        version: Some(version),
        long_context_version: None,
        standard: rates,
        priority: rates,
        ultrafast_multiplier: 1,
        write_premium: false,
        limits: Limits {
            input: context,
            output,
            context: Some(context),
        },
    }
}
const RESPONSES: &[TextPrice] = &[
    TextPrice {
        limits: Limits {
            input: 1 << 40,
            output: 1 << 40,
            context: None,
        },
        ..provider_text(
            &["jev-latest"],
            "typesafe-jev-v1",
            (420, 0, 0),
            1 << 40,
            1 << 40,
        )
    },
    provider_text(
        &["grok-4.6", "grok-4.6-latest", "grok-4.7", "grok-4.7-latest"],
        "grok-high-cache-v1",
        (20_000, 60_000, 5_000),
        500_000,
        500_000,
    ),
    provider_text(
        &[
            "grok-4.3",
            "grok-4.20-0309-reasoning",
            "grok-4.20-0309-non-reasoning",
            "grok-4.20-multi-agent-0309",
            "grok-4.20-reasoning",
            "grok-4.20-non-reasoning",
        ],
        "grok-420-text-v1",
        (12_500, 25_000, 2_000),
        500_000,
        500_000,
    ),
    provider_text(
        &["grok-build", "grok-build-latest", "grok-build-0.1"],
        "grok-build-text-v1",
        (10_000, 20_000, 2_000),
        256_000,
        256_000,
    ),
    provider_text(
        &["grok-composer", "grok-composer-2.5-fast", "composer-2.5"],
        "grok-composer-text-v1",
        (10_000, 20_000, 2_000),
        500_000,
        500_000,
    ),
    provider_text(
        &[
            "grok",
            "grok-latest",
            "grok-4.5",
            "grok-4.5-latest",
            "grok-3-mini",
            "grok-3-mini-fast",
            "grok-4.3-latest",
            "grok-4.20-multi-agent",
            "grok-4.20-multi-agent-latest",
        ],
        "grok-text-v1",
        (20_000, 60_000, 3_000),
        500_000,
        500_000,
    ),
    provider_text(
        &["kimi-k3", "k3"],
        "kimi-k3-text-v1",
        (30_000, 150_000, 3_000),
        1_048_576,
        1_048_576,
    ),
    provider_text(
        &["k3-256k"],
        "k3-256k-text-v1",
        (30_000, 150_000, 3_000),
        262_144,
        262_144,
    ),
    provider_text(
        &["kimi-for-coding"],
        "kimi-for-coding-text-v1",
        (9_500, 40_000, 1_500),
        1_048_576,
        32_768,
    ),
    provider_text(
        &["kimi-for-coding-highspeed"],
        "kimi-for-coding-highspeed-text-v1",
        (9_500, 40_000, 1_500),
        262_144,
        32_768,
    ),
    provider_text(
        &["kimi-k2.6"],
        "kimi-k2.6-text-v1",
        (9_500, 40_000, 1_500),
        262_144,
        262_144,
    ),
    provider_text(
        &["kimi-k2.5"],
        "kimi-k2.5-text-v1",
        (6_000, 30_000, 980),
        262_144,
        262_144,
    ),
    provider_text(
        &["kimi-k2-thinking"],
        "kimi-k2-thinking-text-v1",
        (5_600, 22_400, 1_400),
        262_144,
        262_144,
    ),
    provider_text(
        &["glm-5"],
        "glm-5-text-v1",
        (10_000, 32_000, 2_000),
        204_800,
        131_072,
    ),
    provider_text(
        &["glm-5-turbo"],
        "glm-5-turbo-text-v1",
        (12_000, 40_000, 2_400),
        200_000,
        131_072,
    ),
    provider_text(
        &["glm-4.7"],
        "glm-4.7-text-v1",
        (6_000, 22_000, 1_100),
        204_800,
        131_072,
    ),
    provider_text(
        &["glm-4.7-flashx"],
        "glm-4.7-flashx-text-v1",
        (700, 4_000, 100),
        200_000,
        131_072,
    ),
    provider_text(
        &["glm-4.7-flash"],
        "glm-4.7-flash-text-v1",
        (0, 0, 0),
        200_000,
        131_072,
    ),
    provider_text(
        &["glm-4.6"],
        "glm-4.6-text-v1",
        (6_000, 22_000, 1_100),
        204_800,
        131_072,
    ),
    provider_text(
        &["glm-4.5"],
        "glm-4.5-text-v1",
        (6_000, 22_000, 1_100),
        131_072,
        98_304,
    ),
    provider_text(
        &["glm-4.5-air"],
        "glm-4.5-air-text-v1",
        (2_000, 11_000, 300),
        131_072,
        98_304,
    ),
    provider_text(
        &["glm-4.5-flash"],
        "glm-4.5-flash-text-v1",
        (0, 0, 0),
        131_072,
        98_304,
    ),
    provider_text(
        &["minimax-m2.7-highspeed", "MiniMax-M2.7-highspeed"],
        "minimax-m2.7-highspeed-text-v1",
        (6_000, 24_000, 600),
        204_800,
        131_072,
    ),
    provider_text(
        &["minimax-m2.1", "MiniMax-M2.1"],
        "minimax-m2.1-text-v1",
        (3_000, 12_000, 300),
        204_800,
        131_072,
    ),
    provider_text(
        &["minimax-m2", "MiniMax-M2"],
        "minimax-m2-text-v1",
        (3_000, 12_000, 300),
        204_800,
        131_072,
    ),
    MINIMAX_M27,
    TextPrice {
        models: &["minimax-m2.5", "MiniMax-M2.5"],
        version: Some("minimax-m2.5-text-v1"),
        standard: (3_000, 12_000, 300),
        priority: (3_000, 12_000, 300),
        ..MINIMAX_M27
    },
    TextPrice {
        models: &["minimax-m3", "MiniMax-M3"],
        version: Some("minimax-m3-text-v1"),
        standard: (6_000, 24_000, 1_200),
        priority: (6_000, 24_000, 1_200),
        limits: Limits {
            input: 1_000_000,
            output: 131_072,
            context: Some(1_000_000),
        },
        ..MINIMAX_M27
    },
    GLM_53,
    GLM_52,
    TextPrice {
        models: &["glm-5.1"],
        version: Some("glm-5.1-text-v1"),
        limits: Limits {
            input: 200_000,
            output: 131_072,
            context: Some(200_000),
        },
        ..GLM_52
    },
    TextPrice {
        models: &[
            "deepseek-flash",
            "deepseek-v4-flash",
            "deepseek-v4-flash-vision-exp",
        ],
        version: Some("deepseek-v4-flash-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (2200, 6600, 70),
        priority: (2200, 6600, 70),
        ultrafast_multiplier: 1,
        limits: DEEPSEEK_LIMITS,
    },
    TextPrice {
        models: &["deepseek-v4-pro", "deepseek-v4-pro-0813"],
        version: Some("deepseek-v4-pro-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (6600, 19800, 220),
        priority: (6600, 19800, 220),
        ultrafast_multiplier: 1,
        limits: DEEPSEEK_LIMITS,
    },
    TextPrice {
        models: &["gpt-4.1-2025-04-14"],
        version: Some("gpt-4.1-2025-04-14-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (20000, 80000, 5000),
        priority: (40000, 160000, 10000),
        ultrafast_multiplier: 2,
        limits: GPT41,
    },
    TextPrice {
        models: &["gpt-4.1-mini-2025-04-14"],
        version: Some("gpt-4.1-mini-2025-04-14-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (4000, 16000, 1000),
        priority: (8000, 32000, 2000),
        ultrafast_multiplier: 2,
        limits: GPT41,
    },
    TextPrice {
        models: &["gpt-4.1-mini", "gpt-4.1-mini-2025-04-14"],
        version: None,
        long_context_version: None,
        write_premium: false,
        standard: (4000, 16000, 1000),
        priority: (7000, 28000, 1750),
        ultrafast_multiplier: 2,
        limits: GPT41,
    },
    TextPrice {
        models: &["gpt-4.1", "gpt-4.1-2025-04-14"],
        version: Some("gpt-4.1-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (20000, 80000, 5000),
        priority: (35000, 140000, 8750),
        ultrafast_multiplier: 2,
        limits: GPT41,
    },
    TextPrice {
        models: &["gpt-4.1-nano", "gpt-4.1-nano-2025-04-14"],
        version: Some("gpt-4.1-nano-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (1000, 4000, 250),
        priority: (2000, 8000, 500),
        ultrafast_multiplier: 2,
        limits: GPT41,
    },
    TextPrice {
        models: &["gpt-5", "gpt-5-2025-08-07"],
        version: Some("gpt-5-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (12500, 100000, 1250),
        priority: (25000, 200000, 2500),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5-mini", "gpt-5-mini-2025-08-07"],
        version: Some("gpt-5-mini-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (2500, 20000, 250),
        priority: (4500, 36000, 450),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5-nano"],
        version: Some("gpt-5-nano-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (500, 4000, 50),
        priority: (25000, 4000, 50),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5-nano-2025-08-07"],
        version: Some("gpt-5-nano-2025-08-07-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (500, 4000, 50),
        priority: (1000, 8000, 100),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5.1", "gpt-5.1-2025-11-13"],
        version: Some("gpt-5.1-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (12500, 100000, 1250),
        priority: (25000, 200000, 2500),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5-codex"],
        version: Some("gpt-5-codex-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (12500, 100000, 1250),
        priority: (25000, 200000, 2500),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5.1-codex"],
        version: Some("gpt-5.1-codex-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (12500, 100000, 1250),
        priority: (25000, 200000, 2500),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5.1-codex-mini"],
        version: Some("gpt-5.1-codex-mini-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (2500, 20000, 250),
        priority: (4500, 36000, 450),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5.1-codex-max"],
        version: Some("gpt-5.1-codex-max-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (12500, 100000, 1250),
        priority: (25000, 200000, 2500),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5.2", "gpt-5.2-2025-12-11"],
        version: Some("gpt-5.2-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (17500, 140000, 1750),
        priority: (35000, 280000, 3500),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5.2-codex"],
        version: Some("gpt-5.2-codex-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (17500, 140000, 1750),
        priority: (35000, 280000, 3500),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5.3-codex"],
        version: Some("gpt-5.3-codex-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (17500, 140000, 1750),
        priority: (35000, 280000, 3500),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5.3-codex-spark"],
        version: Some("gpt-5.3-codex-spark-v1"),
        long_context_version: None,
        write_premium: false,
        standard: (17500, 140000, 1750),
        priority: (35000, 280000, 3500),
        ultrafast_multiplier: 2,
        limits: CODEX,
    },
    TextPrice {
        models: &["gpt-5.6-sol"],
        version: Some("gpt-5.6-sol-v1"),
        long_context_version: Some("gpt-5.6-sol-long-v1"),
        write_premium: true,
        standard: (50000, 300000, 5000),
        priority: (100000, 600000, 10000),
        ultrafast_multiplier: 2,
        limits: Limits {
            input: 1050000,
            output: 128_000,
            context: None,
        },
    },
    TextPrice {
        models: &["gpt-5.6-terra"],
        version: Some("gpt-5.6-terra-v1"),
        long_context_version: Some("gpt-5.6-terra-long-v1"),
        write_premium: true,
        standard: (20000, 120000, 2000),
        priority: (40000, 240000, 4000),
        ultrafast_multiplier: 2,
        limits: Limits {
            input: 1050000,
            output: 128_000,
            context: None,
        },
    },
    TextPrice {
        models: &["gpt-5.6-luna"],
        version: Some("gpt-5.6-luna-v1"),
        long_context_version: Some("gpt-5.6-luna-long-v1"),
        write_premium: true,
        standard: (2000, 12000, 200),
        priority: (4000, 24000, 400),
        ultrafast_multiplier: 2,
        limits: Limits {
            input: 1050000,
            output: 128_000,
            context: None,
        },
    },
    TextPrice {
        models: &["gpt-6-sol"],
        version: Some("gpt-6-sol-v1"),
        long_context_version: Some("gpt-6-sol-long-v1"),
        write_premium: true,
        standard: (20000, 100000, 2000),
        priority: (40000, 200000, 4000),
        ultrafast_multiplier: 2,
        limits: Limits {
            input: 922000,
            output: 128_000,
            context: None,
        },
    },
    TextPrice {
        models: &["gpt-6-luna"],
        version: Some("gpt-6-luna-v1"),
        long_context_version: Some("gpt-6-luna-long-v1"),
        write_premium: true,
        standard: (1000, 5000, 100),
        priority: (2000, 10000, 200),
        ultrafast_multiplier: 2,
        limits: Limits {
            input: 922000,
            output: 128_000,
            context: None,
        },
    },
    TextPrice {
        models: &["gpt-6-astra", "gpt-6"],
        version: Some("gpt-6-astra-v1"),
        long_context_version: Some("gpt-6-astra-long-v1"),
        write_premium: true,
        standard: (100000, 500000, 10000),
        priority: (200000, 1000000, 20000),
        ultrafast_multiplier: 6,
        limits: Limits {
            input: 1050000,
            output: 128_000,
            context: Some(1_050_000),
        },
    },
    TextPrice {
        models: &["gpt-6.1-sol"],
        version: Some("gpt-6.1-sol-v1"),
        long_context_version: Some("gpt-6.1-sol-long-v1"),
        write_premium: true,
        standard: (20000, 100000, 1000),
        priority: (40000, 200000, 2000),
        ultrafast_multiplier: 6,
        limits: Limits {
            input: 872000,
            output: 128_000,
            context: Some(872_000),
        },
    },
    TextPrice {
        models: &["gpt-6.1-terra"],
        version: Some("gpt-6.1-terra-v1"),
        long_context_version: Some("gpt-6.1-terra-long-v1"),
        write_premium: true,
        standard: (10000, 50000, 500),
        priority: (20000, 100000, 1000),
        ultrafast_multiplier: 2,
        limits: Limits {
            input: 922000,
            output: 128_000,
            context: None,
        },
    },
    GPT63_ASTRA,
    GPT62_ASTRA,
    GPT62_SOL,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tariff {
    GrokSearch {
        x: bool,
    },
    AlphaSearch {
        hosted: bool,
    },
    GeminiNative,
    ProviderText,
    Embeddings,
    Audio,
    Videos,
    Images,
    Messages,
    Responses {
        card: &'static TextPrice,
        long_context: bool,
    },
}
impl Tariff {
    pub(super) fn receipt_kind(self) -> &'static str {
        match self {
            Self::Messages => "messages-v1",
            Self::GrokSearch { .. }
            | Self::AlphaSearch { .. }
            | Self::GeminiNative
            | Self::ProviderText
            | Self::Embeddings
            | Self::Audio
            | Self::Videos
            | Self::Images
            | Self::Responses { .. } => "responses-mini-v1",
        }
    }
    pub(super) fn version(self) -> Option<&'static str> {
        match self {
            Self::Messages => None,
            Self::GrokSearch { x: false } => Some("grok-web-search-v1"),
            Self::GrokSearch { x: true } => Some("grok-x-search-v1"),
            Self::AlphaSearch { hosted: false } => Some("alpha-search-v1"),
            Self::AlphaSearch { hosted: true } => Some("alpha-search-hosted-v1"),
            Self::GeminiNative => Some("gemini-count-v1"),
            Self::ProviderText => Some("provider-text-v1"),
            Self::Embeddings => Some("embeddings-v1"),
            Self::Images => Some("images-v2"),
            Self::Videos => Some("videos-v1"),
            Self::Audio => Some("grok-voice-v1"),
            Self::Responses {
                card,
                long_context: true,
            } => card.long_context_version,
            Self::Responses { card, .. } => card.version,
        }
    }
    pub(crate) fn from_receipt(kind: &str, version: Option<&str>) -> Option<Self> {
        match kind {
            "responses-mini-v1"
                if matches!(version, Some("grok-web-search-v1" | "grok-x-search-v1")) =>
            {
                Some(Self::GrokSearch {
                    x: version == Some("grok-x-search-v1"),
                })
            }
            "responses-mini-v1"
                if matches!(version, Some("alpha-search-v1" | "alpha-search-hosted-v1")) =>
            {
                Some(Self::AlphaSearch {
                    hosted: version == Some("alpha-search-hosted-v1"),
                })
            }
            "responses-mini-v1" if version == Some("gemini-count-v1") => Some(Self::GeminiNative),
            "responses-mini-v1" if version == Some("provider-text-v1") => Some(Self::ProviderText),
            "responses-mini-v1" if version == Some("embeddings-v1") => Some(Self::Embeddings),
            "responses-mini-v1" if version == Some("grok-voice-v1") => Some(Self::Audio),
            "responses-mini-v1" if version == Some("videos-v1") => Some(Self::Videos),
            "messages-v1" if version.is_none() => Some(Self::Messages),
            "responses-mini-v1" if matches!(version, Some("images-count-v1" | "images-v2")) => {
                Some(Self::Images)
            }
            "responses-mini-v1" => RESPONSES.iter().chain(PROMOTIONS).find_map(|card| {
                if card.version == version {
                    Some(Self::Responses {
                        card,
                        long_context: false,
                    })
                } else if version.is_some() && card.long_context_version == version {
                    Some(Self::Responses {
                        card,
                        long_context: true,
                    })
                } else {
                    None
                }
            }),
            _ => None,
        }
    }
    pub(super) fn responses(model: &str) -> Option<Self> {
        let model = if model
            .strip_prefix("gpt-6.3-astra-")
            .is_some_and(crate::accounts::model_names::valid_date)
        {
            "gpt-6.3-astra"
        } else {
            model
        };
        RESPONSES
            .iter()
            .find(|p| p.models.contains(&model))
            .map(|card| Self::Responses {
                card,
                long_context: false,
            })
    }
    /// Billing lookup accepts the catalog spelling behind a provider prefix.
    /// Keep transport validation and SQLite receipt identity exact.
    pub(super) fn responses_price_id(model: &str) -> Option<&'static str> {
        let normalized = crate::accounts::model_names::catalog_name(model);
        let id = crate::accounts::model_names::gpt62_or_63_profile(model)
            .or_else(|| crate::accounts::model_names::gpt61_profile(model))
            .unwrap_or(&normalized);
        RESPONSES
            .iter()
            .flat_map(|card| card.models.iter().copied())
            .find(|name| *name == id)
    }

    pub(super) fn at_request_time(self, timestamp: i64, tier: Option<ServiceTier>) -> Self {
        if timestamp < GPT62_PROMOTION_END
            && tier == Some(ServiceTier::Ultrafast)
            && let Self::Responses { card, long_context } = self
            && let Some(promotion) = PROMOTIONS.iter().find(|p| p.models == card.models)
        {
            return Self::Responses {
                card: promotion,
                long_context,
            };
        }
        self
    }
    pub(super) fn with_long_context(self, enabled: bool) -> Self {
        match self {
            Self::Responses { card, .. } => Self::Responses {
                card,
                long_context: enabled && card.long_context_version.is_some(),
            },
            Self::GrokSearch { .. }
            | Self::AlphaSearch { .. }
            | Self::GeminiNative
            | Self::ProviderText
            | Self::Embeddings
            | Self::Audio
            | Self::Videos
            | Self::Images
            | Self::Messages => self,
        }
    }
    pub(crate) fn long_context_applies(self, full_input: u64) -> bool {
        matches!(
            self,
            Self::Responses {
                long_context: true,
                ..
            }
        ) && full_input > 272_000
    }
    pub(super) fn priced(self, model: &str) -> bool {
        match self {
            Self::GrokSearch { .. }
            | Self::AlphaSearch { .. }
            | Self::GeminiNative
            | Self::ProviderText
            | Self::Embeddings
            | Self::Audio
            | Self::Videos => crate::accounts::openai_ws::model_name(model),
            Self::Images => crate::image_request::compatible_model(model),
            Self::Messages => super::messages::priced_v1(model),
            Self::Responses { card, .. } => card.models.contains(&model),
        }
    }
    pub(super) fn response_matches(selected: &str, reported: &str) -> bool {
        fn base(model: &str) -> &str {
            model
                .get(..model.len().saturating_sub(11))
                .filter(|prefix| {
                    let suffix = &model[prefix.len()..];
                    suffix
                        .strip_prefix('-')
                        .is_some_and(crate::accounts::model_names::date_spelling)
                })
                .unwrap_or(model)
        }
        let Some(selected_price) = Self::responses(selected) else {
            return false;
        };
        selected_price.priced(reported)
            || (base(selected) == base(reported) && Self::responses(reported).is_some())
    }
    pub(super) fn limits(self) -> Option<Limits> {
        match self {
            Self::Responses { card, .. } => Some(card.limits),
            Self::GrokSearch { .. } | Self::AlphaSearch { .. } => Some(Limits {
                input: 0,
                output: 1,
                context: None,
            }),
            Self::ProviderText | Self::GeminiNative | Self::Embeddings => Some(Limits {
                input: u32::MAX.into(),
                output: u32::MAX.into(),
                context: None,
            }),
            Self::Audio | Self::Videos | Self::Images | Self::Messages => None,
        }
    }
    fn has_write_premium(self) -> bool {
        matches!(self,Self::Responses{card,..} if card.write_premium)
    }
    fn unit_prices(self, full_input: u64, tier: Option<ServiceTier>) -> (i128, i128, i128) {
        let (i, o, c) = match self {
            Self::GrokSearch { .. }
            | Self::AlphaSearch { .. }
            | Self::GeminiNative
            | Self::ProviderText
            | Self::Embeddings
            | Self::Audio
            | Self::Videos
            | Self::Images => (0, 0, 0),
            Self::Messages => (10_000, 50_000, 0),
            Self::Responses { card, .. } => {
                let (i, o, c) = card.standard;
                match tier {
                    Some(ServiceTier::Priority) => card.priority,
                    Some(ServiceTier::Ultrafast) => {
                        let k = card.ultrafast_multiplier;
                        (k * i, k * o, k * c)
                    }
                    Some(ServiceTier::Flex) => (i / 2, o / 2, c / 2),
                    _ => card.standard,
                }
            }
        };
        if self.long_context_applies(full_input) {
            (2 * i, 3 * o / 2, 2 * c)
        } else {
            (i, o, c)
        }
    }
    pub(crate) fn parts_e10(
        self,
        input: u64,
        output: u64,
        cache: u64,
        tier: Option<ServiceTier>,
    ) -> (i128, i128, i128) {
        let (i, o, c, _) = TextTokens {
            input,
            output,
            cached: cache,
            ..Default::default()
        }
        .parts(self, tier);
        (i, o, c)
    }
    #[cfg(test)]
    pub(super) fn cost(
        self,
        input: u64,
        output: u64,
        cache: u64,
        rate: i64,
        tier: Option<ServiceTier>,
        priority_at_standard: bool,
    ) -> Result<(Amount, Amount)> {
        TextTokens {
            input,
            output,
            cached: cache,
            ..Default::default()
        }
        .cost(self, rate, tier, priority_at_standard)
    }
}

fn scaled_e10(base: i128, user_cost: i128, rate: i64) -> Result<(Amount, Amount)> {
    let actual = user_cost
        .checked_mul(rate.into())
        .and_then(|n| n.checked_add(5_000_000_000))
        .filter(|_| rate >= 0)
        .ok_or_else(Error::storage)?
        / 10_000_000_000;
    Ok((
        Amount::from_units((base + 50) / 100).ok_or_else(Error::storage)?,
        Amount::from_units(actual).ok_or_else(Error::storage)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_text_receipts_restore_exact_versions_and_distinct_windows() {
        for (model, version, rates, context, output) in [
            (
                "k3",
                "kimi-k3-text-v1",
                (30_000, 150_000, 3_000),
                1_048_576,
                1_048_576,
            ),
            (
                "k3-256k",
                "k3-256k-text-v1",
                (30_000, 150_000, 3_000),
                262_144,
                262_144,
            ),
            (
                "kimi-for-coding",
                "kimi-for-coding-text-v1",
                (9_500, 40_000, 1_500),
                1_048_576,
                32_768,
            ),
            (
                "glm-4.7-flash",
                "glm-4.7-flash-text-v1",
                (0, 0, 0),
                200_000,
                131_072,
            ),
            (
                "MiniMax-M2.7-highspeed",
                "minimax-m2.7-highspeed-text-v1",
                (6_000, 24_000, 600),
                204_800,
                131_072,
            ),
        ] {
            let price = Tariff::responses(model).unwrap();
            assert_eq!(price.version(), Some(version));
            let restored = Tariff::from_receipt("responses-mini-v1", Some(version)).unwrap();
            assert!(restored.priced(model));
            assert_eq!(restored.unit_prices(0, None), rates);
            let limits = restored.limits().unwrap();
            assert_eq!((limits.context, limits.output), (Some(context), output));
        }
    }

    #[test]
    fn codex_cards_keep_distinct_models_and_catalog_limits() {
        let codex = Tariff::responses("gpt-5.3-codex").unwrap();
        let wire = codex.limits().unwrap();
        assert_eq!((wire.input, wire.output), (272_000, 128_000));
        assert!(!codex.priced("gpt-5.3-codex-spark"));
        assert_eq!(codex.parts_e10(1, 1, 1, None), (17_500, 140_000, 1_750));
        assert_eq!(
            codex.parts_e10(1, 1, 1, Some(ServiceTier::Flex)),
            (8_750, 70_000, 875)
        );
        let mini = Tariff::responses("gpt-5.1-codex-mini").unwrap();
        assert_eq!(
            mini.parts_e10(1, 1, 1, Some(ServiceTier::Priority)),
            (4_500, 36_000, 450)
        );
        for model in [
            "gpt-5-codex",
            "gpt-5.1-codex-max",
            "gpt-5.2-2025-12-11",
            "gpt-5.2-codex",
            "gpt-5.3-codex-spark",
        ] {
            let t = Tariff::responses(model).unwrap();
            assert_eq!(Tariff::from_receipt(t.receipt_kind(), t.version()), Some(t));
        }
    }

    #[test]
    fn long_context_uses_whole_request_and_restores_the_admitted_policy() {
        use ServiceTier::Priority;
        for model in [
            "gpt-5.6-sol",
            "gpt-5.6-terra",
            "gpt-5.6-luna",
            "gpt-6-sol",
            "gpt-6-luna",
        ] {
            let base = Tariff::responses(model).unwrap();
            let enabled = base.with_long_context(true);
            assert_ne!(base.version(), enabled.version());
            assert_eq!(
                Tariff::from_receipt(enabled.receipt_kind(), enabled.version()),
                Some(enabled)
            );
            assert_eq!(
                enabled.parts_e10(270_000, 123, 2_000, Some(Priority)),
                base.parts_e10(270_000, 123, 2_000, Some(Priority))
            );
            let (i, o, c) = base.parts_e10(270_000, 123, 2_001, Some(Priority));
            assert_eq!(
                enabled.parts_e10(270_000, 123, 2_001, Some(Priority)),
                (2 * i, 3 * o / 2, 2 * c)
            );
            let (b, a) = enabled
                .cost(270_000, 123, 2_001, 100_000_000, Some(Priority), true)
                .unwrap_or_else(|_| panic!("invalid price"));
            assert_eq!(
                b.text(),
                enabled
                    .cost(270_000, 123, 2_001, 100_000_000, Some(Priority), false)
                    .unwrap_or_else(|_| panic!("invalid price"))
                    .1
                    .text()
            );
            assert_eq!(
                a.text(),
                enabled
                    .cost(270_000, 123, 2_001, 100_000_000, None, false)
                    .unwrap_or_else(|_| panic!("invalid price"))
                    .1
                    .text()
            );
        }
    }

    #[test]
    fn ttl_writes_follow_the_billed_tier_and_separate_customer_price() {
        let tariff = Tariff::responses("gpt-6.2-sol")
            .unwrap()
            .with_long_context(true);
        let tokens = TextTokens {
            images: Default::default(),
            input: 270000,
            output: 100,
            cached: 1000,
            writes: CacheWrites {
                total: 1001,
                short: 1,
                long: 1000,
                ..Default::default()
            },
        };
        let standard = tokens.parts(tariff, None);
        assert_eq!(
            standard,
            (10_800_000_000, 15_000_000, 2_000_000, 100_050_000)
        );
        let priority = Some(ServiceTier::Priority);
        let (base, actual) = tokens
            .cost(tariff, 100_000_000, priority, true)
            .ok()
            .unwrap();
        assert_eq!(
            (base.text(), actual.text()),
            ("2.18341000".into(), "1.09170500".into())
        );
        let ultra = Some(ServiceTier::Ultrafast);
        let promo = tariff.at_request_time(GPT62_PROMOTION_END - 1, ultra);
        assert_eq!(tokens.parts(promo, ultra).3, standard.3 * 3);
        assert_eq!(
            tokens.parts(tariff, Some(ServiceTier::Flex)).3,
            standard.3 / 2
        );
        assert_eq!(
            tokens.parts(Tariff::responses("gpt-4.1").unwrap(), None).3,
            0
        );
    }

    #[test]
    fn ultrafast_cutoff_preserves_model_and_long_context_price_on_recovery() {
        let cutoff = "2027-03-01T08:00:00Z"
            .parse::<chrono::DateTime<chrono::Utc>>()
            .unwrap()
            .timestamp();
        for (model, before, after) in [
            ("gpt-6.3-astra", 3, 6),
            ("gpt-6.2-astra", 3, 6),
            ("gpt-6.2-sol", 3, 6),
            ("gpt-6-astra", 6, 6),
            ("gpt-6.1-sol", 6, 6),
            ("gpt-6.1-terra", 2, 2),
        ] {
            for long in [true, false] {
                let t = Tariff::responses(model).unwrap().with_long_context(long);
                for (at, factor) in [(cutoff - 1, before), (cutoff, after)] {
                    let tier = Some(ServiceTier::Ultrafast);
                    let admitted = t.at_request_time(at, tier);
                    let restored =
                        Tariff::from_receipt(admitted.receipt_kind(), admitted.version()).unwrap();
                    assert_eq!(restored, admitted);
                    let (i, o, c) = t.parts_e10(270_000, 125, 2001, None);
                    assert_eq!(
                        restored.parts_e10(270_000, 125, 2001, tier),
                        (i * factor, o * factor, c * factor)
                    );
                    assert_eq!(t.at_request_time(at, Some(ServiceTier::Priority)), t);
                }
            }
        }
        let limits = Tariff::responses("gpt-6.1-sol").unwrap().limits().unwrap();
        assert!(limits.contains(872_000 - 1, 1));
        assert!(!limits.contains(872_000, 1));
        assert!(Tariff::response_matches(
            "gpt-6.3-astra-2026-12-01",
            "gpt-6.3-astra"
        ));
        assert!(Tariff::response_matches(
            "gpt-6.3-astra",
            "gpt-6.3-astra-2026-12-01"
        ));
        assert!(Tariff::responses("gpt-6.3-astra-2026-02-29").is_none());
        assert!(Tariff::response_matches("gpt-6", "gpt-6-astra"));
        assert!(!Tariff::response_matches("gpt-6.2-sol", "gpt-6.2-astra"));
    }

    #[test]
    fn exact_date_prices_and_legacy_fingerprints_can_coexist() {
        use ServiceTier::Priority;
        let current = Tariff::responses("gpt-4.1-mini-2025-04-14").unwrap();
        let old = Tariff::from_receipt("responses-mini-v1", None).unwrap();
        assert_eq!(
            current.parts_e10(1, 1, 1, Some(Priority)),
            (8000, 32000, 2000)
        );
        assert_eq!(old.parts_e10(1, 1, 1, Some(Priority)), (7000, 28000, 1750));
        assert!(old.priced("gpt-4.1-mini-2025-04-14"));
        assert!(Tariff::response_matches(
            "gpt-4.1-mini",
            "gpt-4.1-mini-2025-04-14"
        ));
        let nano = Tariff::responses("gpt-5-nano").unwrap();
        let dated = Tariff::responses("gpt-5-nano-2025-08-07").unwrap();
        assert_eq!(nano.parts_e10(1, 1, 1, Some(Priority)), (25000, 4000, 50));
        assert_eq!(dated.parts_e10(1, 1, 1, Some(Priority)), (1000, 8000, 100));
        assert!(Tariff::response_matches(
            "gpt-5-nano-2025-08-07",
            "gpt-5-nano"
        ));
        assert!(!Tariff::response_matches(
            "gpt-5.3-codex",
            "gpt-5.3-codex-spark"
        ));
    }

    #[test]
    fn service_tier_costs_keep_catalog_cache_precision() {
        use ServiceTier::{Flex, Priority, Ultrafast};
        for (tariff, tier, parts) in [
            ("gpt-4.1", Priority, (35000, 140000, 8750)),
            ("gpt-4.1-mini", Priority, (7000, 28000, 1750)),
            ("gpt-4.1-nano", Priority, (2000, 8000, 500)),
            ("gpt-4.1-nano", Flex, (500, 2000, 125)),
            ("gpt-4.1", Ultrafast, (40000, 160000, 10000)),
        ] {
            assert_eq!(
                Tariff::responses(tariff)
                    .unwrap()
                    .parts_e10(1, 1, 1, Some(tier)),
                parts
            );
        }
    }

    #[test]
    fn frozen_responses_rates_round_once_at_wallet_precision() {
        for (model, input, output, cached, rate, base, actual) in [
            (
                "gpt-4.1-2025-04-14",
                80,
                10,
                20,
                100_000_000,
                "0.00025000",
                "0.00025000",
            ),
            (
                "gpt-4.1-nano",
                0,
                0,
                1,
                50_000_000,
                "0.00000003",
                "0.00000001",
            ),
            (
                "gpt-4.1-nano-2025-04-14",
                0,
                0,
                2,
                100_000_000,
                "0.00000005",
                "0.00000005",
            ),
            (
                "gpt-4.1-mini",
                80,
                10,
                20,
                100_000_000,
                "0.00005000",
                "0.00005000",
            ),
        ] {
            let t = Tariff::responses(model).unwrap();
            assert_eq!(Tariff::from_receipt(t.receipt_kind(), t.version()), Some(t));
            let (b, a) = t
                .cost(input, output, cached, rate, None, false)
                .ok()
                .unwrap();
            assert_eq!((b.text(), a.text()), (base.into(), actual.into()));
        }
        assert_eq!(
            Tariff::from_receipt("messages-v1", Some("gpt-4.1-v1")),
            None
        );
    }
}
