use super::{Error, Result};
use crate::payment_config::Inputs;
use Kind::*;
use serde_json::{Map, Value};

#[derive(Clone, Copy)]
enum Kind {
    Amount,
    Integer,
    Methods,
    Bool,
    Multiplier,
    Tiers,
    Rate,
    Fee,
    Text,
    Source,
    Flag,
}
// Dedicated payment API field, panel field, persisted setting, value contract.
const FIELDS: &[(&str, &str, &str, Kind)] = &[
    (
        "min_amount",
        "payment_min_amount",
        "MIN_RECHARGE_AMOUNT",
        Amount,
    ),
    (
        "max_amount",
        "payment_max_amount",
        "MAX_RECHARGE_AMOUNT",
        Amount,
    ),
    (
        "daily_limit",
        "payment_daily_limit",
        "DAILY_RECHARGE_LIMIT",
        Amount,
    ),
    (
        "order_timeout_minutes",
        "payment_order_timeout_minutes",
        "ORDER_TIMEOUT_MINUTES",
        Integer,
    ),
    (
        "max_pending_orders",
        "payment_max_pending_orders",
        "MAX_PENDING_ORDERS",
        Integer,
    ),
    (
        "enabled_payment_types",
        "payment_enabled_types",
        "ENABLED_PAYMENT_TYPES",
        Methods,
    ),
    (
        "balance_disabled",
        "payment_balance_disabled",
        "BALANCE_PAYMENT_DISABLED",
        Bool,
    ),
    (
        "balance_recharge_multiplier",
        "payment_balance_recharge_multiplier",
        "BALANCE_RECHARGE_MULTIPLIER",
        Multiplier,
    ),
    (
        "recharge_bonus_tiers",
        "payment_recharge_bonus_tiers",
        "recharge_bonus_percent_tiers",
        Tiers,
    ),
    (
        "subscription_usd_to_cny_rate",
        "payment_subscription_usd_to_cny_rate",
        "SUBSCRIPTION_USD_TO_CNY_RATE",
        Rate,
    ),
    (
        "recharge_fee_rate",
        "payment_recharge_fee_rate",
        "RECHARGE_FEE_RATE",
        Fee,
    ),
    (
        "refund_fee_rate",
        "payment_refund_fee_rate",
        "REFUND_FEE_RATE",
        Fee,
    ),
    (
        "load_balance_strategy",
        "payment_load_balance_strategy",
        "LOAD_BALANCE_STRATEGY",
        Text,
    ),
    (
        "product_name_prefix",
        "payment_product_name_prefix",
        "PRODUCT_NAME_PREFIX",
        Text,
    ),
    (
        "product_name_suffix",
        "payment_product_name_suffix",
        "PRODUCT_NAME_SUFFIX",
        Text,
    ),
    (
        "help_image_url",
        "payment_help_image_url",
        "PAYMENT_HELP_IMAGE_URL",
        Text,
    ),
    ("help_text", "payment_help_text", "PAYMENT_HELP_TEXT", Text),
    (
        "cancel_rate_limit_enabled",
        "payment_cancel_rate_limit_enabled",
        "CANCEL_RATE_LIMIT_ENABLED",
        Bool,
    ),
    (
        "cancel_rate_limit_max",
        "payment_cancel_rate_limit_max",
        "CANCEL_RATE_LIMIT_MAX",
        Integer,
    ),
    (
        "cancel_rate_limit_window",
        "payment_cancel_rate_limit_window",
        "CANCEL_RATE_LIMIT_WINDOW",
        Integer,
    ),
    (
        "cancel_rate_limit_unit",
        "payment_cancel_rate_limit_unit",
        "CANCEL_RATE_LIMIT_UNIT",
        Text,
    ),
    (
        "cancel_rate_limit_window_mode",
        "payment_cancel_rate_limit_window_mode",
        "CANCEL_RATE_LIMIT_WINDOW_MODE",
        Text,
    ),
    (
        "alipay_force_qrcode",
        "payment_alipay_force_qrcode",
        "ALIPAY_FORCE_QRCODE",
        Bool,
    ),
    (
        "alipay_mobile_precreate_deep_link",
        "payment_alipay_mobile_precreate_deep_link",
        "ALIPAY_MOBILE_PRECREATE_DEEP_LINK",
        Bool,
    ),
    (
        "payment_visible_method_alipay_source",
        "payment_visible_method_alipay_source",
        "payment_visible_method_alipay_source",
        Source,
    ),
    (
        "payment_visible_method_wxpay_source",
        "payment_visible_method_wxpay_source",
        "payment_visible_method_wxpay_source",
        Source,
    ),
    (
        "payment_visible_method_alipay_enabled",
        "payment_visible_method_alipay_enabled",
        "payment_visible_method_alipay_enabled",
        Flag,
    ),
    (
        "payment_visible_method_wxpay_enabled",
        "payment_visible_method_wxpay_enabled",
        "payment_visible_method_wxpay_enabled",
        Flag,
    ),
];

#[derive(Default)]
pub(crate) struct Patch {
    pub(super) values: Inputs,
    pub(crate) panel_fields: Vec<&'static str>,
}

impl Patch {
    pub(crate) fn parse(input: &mut Map<String, Value>, panel: bool) -> Result<Self> {
        let mut patch = Self::default();
        for &(api, field, key, kind) in FIELDS {
            let Some(value) = input
                .remove(if panel { field } else { api })
                .filter(|v| !v.is_null())
            else {
                continue;
            };
            let raw = encode(api, kind, &value, panel)?;
            // The historical multiplier has a fixed value in every read and calculation.
            if !matches!(kind, Multiplier) {
                patch.values.insert(key.to_owned(), raw);
            }
            patch.panel_fields.push(field);
        }
        Ok(patch)
    }
}

pub(super) fn panel_values(inputs: &Inputs, config: &Value) -> Map<String, Value> {
    FIELDS
        .iter()
        .map(|&(api, panel, key, kind)| {
            let raw = inputs.get(key).map(String::as_str).unwrap_or("");
            let value = match kind {
                Source => source(api, raw).into(),
                Flag => (raw == "true").into(),
                _ => config[api].clone(),
            };
            (panel.into(), value)
        })
        .collect()
}

fn source(api: &str, raw: &str) -> &'static str {
    let method = if api == "payment_visible_method_alipay_source" {
        "alipay"
    } else {
        "wxpay"
    };
    match (
        method,
        crate::payment_config::limits::source_key(method, raw),
    ) {
        ("alipay", Some("alipay")) => "official_alipay",
        ("alipay", Some("easypay")) => "easypay_alipay",
        ("wxpay", Some("wxpay")) => "official_wxpay",
        ("wxpay", Some("easypay")) => "easypay_wxpay",
        _ => "",
    }
}

fn invalid() -> Error {
    Error::Protected("", "Invalid request: invalid payment configuration")
}

fn encode(api: &str, kind: Kind, value: &Value, panel: bool) -> Result<String> {
    match kind {
        Bool | Flag => Ok(value.as_bool().ok_or_else(invalid)?.to_string()),
        Text | Source => {
            let raw = value.as_str().ok_or_else(invalid)?;
            if panel && matches!(kind, Source) && !raw.trim().is_empty() {
                let normalized = source(api, raw);
                if normalized.is_empty() {
                    return Err(Error::Protected(
                        "INVALID_PAYMENT_VISIBLE_METHOD_SOURCE",
                        if api == "payment_visible_method_alipay_source" {
                            "alipay source must be one of the supported payment providers"
                        } else {
                            "wxpay source must be one of the supported payment providers"
                        },
                    ));
                }
                return Ok(normalized.into());
            }
            Ok(raw.to_owned())
        }
        Integer => {
            let n = value.as_i64().ok_or_else(invalid)?;
            Ok(if n > 0 { n.to_string() } else { String::new() })
        }
        Methods => {
            let methods: Vec<String> =
                serde_json::from_value(value.clone()).map_err(|_| invalid())?;
            Ok(methods.join(","))
        }
        Tiers => {
            let rows =
                crate::wallet::valid_recharge_tiers(&value.to_string()).map_err(|issue| {
                    let (reason, message) = issue.panel_error();
                    Error::Protected(reason, message)
                })?;
            Ok(serde_json::json!(crate::wallet::tier_values(rows)).to_string())
        }
        Amount | Multiplier | Rate | Fee => {
            let number = value.as_number().ok_or_else(invalid)?;
            let n = number
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(invalid)?;
            match kind {
                Amount => Ok(if n > 0.0 {
                    format!("{n:.2}")
                } else {
                    String::new()
                }),
                Multiplier if n == 1.0 => Ok("1".into()),
                Multiplier => Err(Error::Protected(
                    "INVALID_BALANCE_RECHARGE_MULTIPLIER",
                    "balance recharge multiplier is permanently fixed at 1",
                )),
                Rate if n < 0.0 => Err(Error::Protected(
                    "INVALID_SUBSCRIPTION_USD_TO_CNY_RATE",
                    "legacy subscription USD to CNY rate must be non-negative",
                )),
                Rate => Ok(if n > 0.0 {
                    number.to_string()
                } else {
                    String::new()
                }),
                Fee => {
                    let (reason, range, precision) = if api == "refund_fee_rate" {
                        (
                            "INVALID_REFUND_FEE_RATE",
                            "refund fee rate must be between 0 and 100",
                            "refund fee rate allows at most 2 decimal places",
                        )
                    } else {
                        (
                            "INVALID_RECHARGE_FEE_RATE",
                            "recharge fee rate must be between 0 and 100",
                            "recharge fee rate allows at most 2 decimal places",
                        )
                    };
                    if !(0.0..=100.0).contains(&n) {
                        return Err(Error::Protected(reason, range));
                    }
                    let cents = crate::groups::point_units(number.as_str(), 2)
                        .map_err(|_| Error::Protected(reason, precision))?;
                    Ok(crate::groups::point_number(cents, 2).to_string())
                }
                _ => unreachable!(),
            }
        }
    }
}
