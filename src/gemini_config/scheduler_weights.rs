//! OpenAI scheduler score coefficients. Used for ranking, independently of billing rates.
use anyhow::{Context, Result};
use serde::Deserialize;

pub(crate) const PREFIX: &str = "openai_advanced_scheduler_weight_";

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct SchedulerWeights {
    pub priority: f64,
    pub load: f64,
    pub queue: f64,
    pub error_rate: f64,
    pub ttft: f64,
    pub reset: f64,
    pub quota_headroom: f64,
    pub upstream_cost: f64,
    pub previous_response: f64,
    pub session_sticky: f64,
}

impl Default for SchedulerWeights {
    fn default() -> Self {
        Self {
            priority: 1.0,
            load: 1.0,
            queue: 0.7,
            error_rate: 0.8,
            ttft: 0.5,
            reset: 0.0,
            quota_headroom: 0.0,
            upstream_cost: 0.0,
            previous_response: 5.0,
            session_sticky: 3.0,
        }
    }
}

impl SchedulerWeights {
    pub(crate) fn entries(&mut self) -> [(&'static str, &mut f64); 10] {
        [
            (
                "openai_advanced_scheduler_weight_priority",
                &mut self.priority,
            ),
            ("openai_advanced_scheduler_weight_load", &mut self.load),
            ("openai_advanced_scheduler_weight_queue", &mut self.queue),
            (
                "openai_advanced_scheduler_weight_error_rate",
                &mut self.error_rate,
            ),
            ("openai_advanced_scheduler_weight_ttft", &mut self.ttft),
            ("openai_advanced_scheduler_weight_reset", &mut self.reset),
            (
                "openai_advanced_scheduler_weight_quota_headroom",
                &mut self.quota_headroom,
            ),
            (
                "openai_advanced_scheduler_weight_upstream_cost",
                &mut self.upstream_cost,
            ),
            (
                "openai_advanced_scheduler_weight_previous_response",
                &mut self.previous_response,
            ),
            (
                "openai_advanced_scheduler_weight_session_sticky",
                &mut self.session_sticky,
            ),
        ]
    }

    pub(crate) fn valid(mut self) -> bool {
        let base = self.priority
            + self.load
            + self.queue
            + self.error_rate
            + self.ttft
            + self.reset
            + self.quota_headroom
            + self.upstream_cost;
        base > 0.0
            && (base + self.previous_response + self.session_sticky).is_finite()
            && self
                .entries()
                .into_iter()
                .all(|(_, v)| v.is_finite() && *v >= 0.0)
    }

    pub(super) fn configure(&mut self, env: &impl Fn(&str) -> Option<String>) -> Result<()> {
        for (key, weight) in self.entries() {
            let var = format!(
                "GATEWAY_OPENAI_WS_SCHEDULER_SCORE_WEIGHTS_{}",
                key[PREFIX.len()..].to_ascii_uppercase()
            );
            if let Some(raw) = env(&var) {
                *weight = parse_number(raw.trim()).with_context(|| format!("invalid {var}"))?;
            }
        }
        anyhow::ensure!(
            self.valid(),
            "gateway.openai_ws.scheduler_score_weights requires finite nonnegative weights with a positive base sum and finite total"
        );
        Ok(())
    }
}

// strconv.ParseFloat accepts digit separators and hexadecimal literals in panel and deployment text.
pub(crate) fn parse_number(raw: &str) -> Option<f64> {
    if let Ok(value) = raw.parse() {
        return Some(value);
    }
    use std::sync::LazyLock;
    static LITERAL: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
        r"\A[+-]?(?:0[xX](?:_?[0-9a-fA-F](?:_?[0-9a-fA-F])*(?:\.(?:[0-9a-fA-F](?:_?[0-9a-fA-F])*)?)?|\.[0-9a-fA-F](?:_?[0-9a-fA-F])*)[pP][+-]?[0-9](?:_?[0-9])*",
        r"|(?:[0-9](?:_?[0-9])*(?:\.(?:[0-9](?:_?[0-9])*)?)?|\.[0-9](?:_?[0-9])*)(?:[eE][+-]?[0-9](?:_?[0-9])*)?)\z"
    )).expect("valid numeric literal pattern")
    });
    if !LITERAL.is_match(raw) {
        return None;
    }
    let clean = raw.replace('_', "");
    let unsigned = clean.trim_start_matches(['+', '-']);
    let Some(hex) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    else {
        return clean.parse().ok();
    };
    let (digits, exp) = hex.split_once(['p', 'P'])?;
    let fraction = digits.split_once('.').map_or(0, |(_, s)| s.len()) as i64;
    let exp = exp.parse::<i64>().unwrap_or(if exp.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    });
    let mantissa =
        bigdecimal::num_bigint::BigUint::parse_bytes(digits.replace('.', "").as_bytes(), 16)?;
    let scale = exp.saturating_sub(fraction * 4);
    let bits = mantissa.bits() as i64;
    let exponent = scale.saturating_add(bits - 1);
    let sign = u64::from(clean.starts_with('-')) << 63;
    if bits == 0 || exponent < -1075 {
        return Some(f64::from_bits(sign));
    }
    if exponent > 1023 {
        return None;
    }
    // Round the integer significand once, including at the subnormal boundary.
    let unit = (exponent - 52).max(-1074);
    let shift = unit - scale;
    use num_traits::ToPrimitive;
    let integer = if shift > 0 {
        let shift = shift as u64;
        let high = (&mantissa >> shift).to_u64()?;
        let halfway = mantissa.bit(shift - 1);
        let round_up = halfway && (high & 1 != 0 || mantissa.trailing_zeros()? < shift - 1);
        high + u64::from(round_up)
    } else {
        mantissa.to_u64()? << ((-shift) as u32)
    };
    let base = ((unit + 1074) as u64) << 52;
    let value = f64::from_bits(sign | (base + integer));
    value.is_finite().then_some(value)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct StickyEscape {
    pub sticky_escape_enabled: bool,
    pub sticky_escape_ttft_ms: i64,
    pub sticky_escape_error_rate: f64,
}

impl Default for StickyEscape {
    fn default() -> Self {
        Self {
            sticky_escape_enabled: true,
            sticky_escape_ttft_ms: 15000,
            sticky_escape_error_rate: 0.5,
        }
    }
}

impl StickyEscape {
    pub(super) fn configure(&mut self, env: impl Fn(&str) -> Option<String>) -> Result<()> {
        if let Some(v) = env("GATEWAY_OPENAI_SCHEDULER_STICKY_ESCAPE_ENABLED") {
            self.sticky_escape_enabled =
                super::parse_switch(&v, "GATEWAY_OPENAI_SCHEDULER_STICKY_ESCAPE_ENABLED")?;
        }
        if let Some(v) = env("GATEWAY_OPENAI_SCHEDULER_STICKY_ESCAPE_TTFT_MS") {
            self.sticky_escape_ttft_ms = v
                .trim()
                .parse()
                .context("invalid gateway.openai_scheduler.sticky_escape_ttft_ms")?;
        }
        if let Some(v) = env("GATEWAY_OPENAI_SCHEDULER_STICKY_ESCAPE_ERROR_RATE") {
            self.sticky_escape_error_rate = parse_number(v.trim())
                .context("invalid gateway.openai_scheduler.sticky_escape_error_rate")?;
        }
        if self.sticky_escape_ttft_ms == 0 {
            self.sticky_escape_ttft_ms = 15000;
        }
        if self.sticky_escape_error_rate == 0.0 {
            self.sticky_escape_error_rate = 0.5;
        }
        anyhow::ensure!(
            self.sticky_escape_ttft_ms > 0,
            "gateway.openai_scheduler.sticky_escape_ttft_ms must be positive"
        );
        anyhow::ensure!(
            (0.0..=1.0).contains(&self.sticky_escape_error_rate),
            "gateway.openai_scheduler.sticky_escape_error_rate must be between 0 and 1"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deployment_weights_merge_yaml_and_environment_and_validate_sums() {
        let mut w: SchedulerWeights = serde_yaml_ng::from_str("reset: 2.5").unwrap();
        w.configure(&|key| {
            (key == "GATEWAY_OPENAI_WS_SCHEDULER_SCORE_WEIGHTS_TTFT").then(|| "1.25".into())
        })
        .unwrap();
        assert_eq!((w.reset, w.ttft, w.priority), (2.5, 1.25, 1.0));
        w.session_sticky = f64::MAX;
        w.priority = f64::MAX;
        assert!(!w.valid());
        let mut empty = SchedulerWeights::default();
        for (_, weight) in empty.entries() {
            *weight = 0.0;
        }
        empty.session_sticky = 1.0;
        assert!(!empty.valid());
    }

    #[test]
    fn go_float_literals_include_separators_and_round_subnormals() {
        for (raw, value) in [
            ("1_2.5", 12.5),
            ("+0X_1.8p+1", 3.0),
            ("0x0.8p-1074", 0.0),
            ("0x1.8p-1074", f64::from_bits(2)),
            ("0x1.00000000000009p0", f64::from_bits(1f64.to_bits() + 1)),
        ] {
            assert_eq!(parse_number(raw), Some(value));
        }
        for raw in ["1_e2", "0x_.8p0", "0x1", "0x1p1024", "1..0"] {
            assert_eq!(parse_number(raw), None);
        }
    }
}
