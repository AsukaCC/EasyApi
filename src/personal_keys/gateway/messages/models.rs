//! Native Messages wire limits from the pinned model_prices_and_context_window.json.
//! Prices themselves are resolved and frozen separately at admission.
use super::super::tariff::Limits;
use super::{ALIAS, FABLE, FABLE_5, FABLE_52, MODEL, MYTHOS_52};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in super::super) struct WireModel {
    names: &'static [&'static str],
    limits: Limits,
    signed_history: bool,
}

impl WireModel {
    pub(in super::super) const HAIKU_45: Self = Self::new(&[MODEL, ALIAS], 200_000, 64_000);

    const fn new(names: &'static [&'static str], input: u64, output: u64) -> Self {
        Self {
            names,
            limits: Limits {
                input,
                output,
                context: None,
            },
            signed_history: false,
        }
    }

    const fn fable(name: &'static [&'static str]) -> Self {
        let mut model = Self::new(name, 1_048_576, 128_000);
        model.limits.context = Some(1_048_576);
        model
    }

    const fn signed(mut self) -> Self {
        self.signed_history = true;
        self
    }

    pub(in super::super) fn parse(name: &str) -> Option<Self> {
        MODELS.iter().copied().find(|m| m.names.contains(&name))
    }

    pub(super) fn signed_history_by_default(self) -> bool {
        self.signed_history
    }
    pub(in super::super) fn limits(self) -> Limits {
        self.limits
    }
}

const MODELS: &[WireModel] = &[
    WireModel::HAIKU_45,
    WireModel::fable(&[FABLE_5]),
    WireModel::fable(&[FABLE]),
    WireModel::fable(&[FABLE_52]).signed(),
    WireModel::fable(&[MYTHOS_52]).signed(),
    WireModel::new(&["claude-3-7-sonnet-20250219"], 200_000, 64_000),
    WireModel::new(&["claude-3-haiku-20240307"], 200_000, 4_096),
    WireModel::new(&["claude-3-opus-20240229"], 200_000, 4_096),
    WireModel::new(
        &["claude-4-opus-20250514", "claude-opus-4-20250514"],
        200_000,
        32_000,
    ),
    WireModel::new(
        &["claude-4-sonnet-20250514", "claude-sonnet-4-20250514"],
        1_000_000,
        64_000,
    ),
    WireModel::new(
        &["claude-opus-4-1", "claude-opus-4-1-20250805"],
        200_000,
        32_000,
    ),
    WireModel::new(
        &["claude-opus-4-5", "claude-opus-4-5-20251101"],
        200_000,
        64_000,
    ),
    WireModel::new(
        &[
            "claude-opus-4-6",
            "claude-opus-4-6-20260205",
            "claude-opus-4-6-thinking",
        ],
        1_000_000,
        128_000,
    ),
    WireModel::new(
        &["claude-opus-4-7", "claude-opus-4-7-20260416"],
        1_000_000,
        128_000,
    ),
    WireModel::new(&["claude-opus-4-8"], 1_000_000, 128_000),
    WireModel::new(&["claude-opus-5"], 1_000_000, 128_000),
    WireModel::new(&["claude-opus-5-5"], 1_000_000, 128_000).signed(),
    WireModel::new(&["claude-haiku-5-5"], 1_000_000, 128_000).signed(),
    WireModel::new(
        &["claude-sonnet-4-5", "claude-sonnet-4-5-20250929"],
        200_000,
        64_000,
    ),
    WireModel::new(&["claude-sonnet-4-5-20250929-v1:0"], 200_000, 64_000),
    WireModel::new(&["claude-sonnet-4-6"], 1_000_000, 64_000),
];

/// Only a catalogued native revision supplies a trustworthy context and cache ceiling.
pub(super) fn vertex_meter_name(name: &str) -> Option<&'static str> {
    let revision = crate::accounts::model_names::vertex_claude_revision(name)?;
    MODELS
        .iter()
        .flat_map(|m| m.names.iter().copied())
        .find(|known| *known == revision)
}

pub(in super::super) fn catalog_price_id(model: &str) -> Option<&'static str> {
    let model = model.trim();
    let id = if model.starts_with("arn:") {
        let native = crate::accounts::model_names::bedrock_claude_id(model)?;
        crate::accounts::model_names::without_bedrock_revision(native)
    } else {
        model.rsplit('/').next()?.trim()
    };
    MODELS
        .iter()
        .flat_map(|model| model.names.iter().copied())
        .find(|name| id.eq_ignore_ascii_case(name))
        .or_else(|| vertex_meter_name(id))
        .or_else(|| {
            let native = crate::accounts::model_names::bedrock_claude_id(id)?;
            catalog_price_id(crate::accounts::model_names::without_bedrock_revision(
                native,
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::super::meter_name;
    use super::WireModel;

    #[test]
    fn only_model_bearing_bedrock_arns_supply_claude_limits() {
        let foundation = "arn:aws:bedrock:us-east-1::foundation-model/anthropic.claude-opus-4-6-v1";
        let profile = "arn:aws-us-gov:bedrock:us-gov-west-1:000000000000:inference-profile/us-gov.anthropic.claude-opus-4-6-v1";
        for arn in [foundation, profile] {
            let meter = super::super::bedrock_meter_name(arn);
            assert_eq!(meter, "claude-opus-4-6");
            assert_eq!(WireModel::parse(meter).unwrap().limits().input, 1_000_000);
            assert_eq!(super::catalog_price_id(arn), Some(meter));
        }
        for unknown in [
            profile.replace(":inference-profile/", ":application-inference-profile/"),
            profile.replace(":000000000000:", ":invalid:"),
            foundation.replace(":bedrock:", ":other:"),
            foundation.replace("/anthropic.", "/nested/anthropic."),
            foundation.replace("anthropic.claude-opus-4-6-v1", "opaque-id"),
        ] {
            assert!(WireModel::parse(super::super::bedrock_meter_name(&unknown)).is_none());
            assert_eq!(super::catalog_price_id(&unknown), None);
        }
    }

    #[test]
    fn vertex_revision_uses_only_the_exact_catalogued_native_meter() {
        let wire = "claude-opus-4-6@20260205";
        let native = "claude-opus-4-6-20260205";
        assert_eq!(meter_name(wire, true), native);
        assert_eq!(WireModel::parse(native).unwrap().limits().input, 1_000_000);
        assert_eq!(meter_name(wire, false), wire);
        for unknown in ["claude-opus-4-6@20260206", "claude-opus-4-6@latest"] {
            assert!(WireModel::parse(meter_name(unknown, true)).is_none());
        }
    }
}
