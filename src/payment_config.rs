//! Display settings only. Never use this read model to authorize payment operations.
use anyhow::{Context, Result, ensure};
use serde_json::{Number, Value, json};
use std::collections::{BTreeMap, HashSet};
pub mod limits;
pub mod stripe_refund;

pub const INPUTS: &[&str] = &[
    "payment_enabled",
    "payment_user_visible",
    "payment_visible_method_alipay_source",
    "payment_visible_method_wxpay_source",
    "payment_visible_method_alipay_enabled",
    "payment_visible_method_wxpay_enabled",
    "subscription_enabled",
    "MIN_RECHARGE_AMOUNT",
    "MAX_RECHARGE_AMOUNT",
    "DAILY_RECHARGE_LIMIT",
    "ORDER_TIMEOUT_MINUTES",
    "MAX_PENDING_ORDERS",
    "ENABLED_PAYMENT_TYPES",
    "BALANCE_PAYMENT_DISABLED",
    "recharge_bonus_percent_tiers",
    "SUBSCRIPTION_USD_TO_CNY_RATE",
    "RECHARGE_FEE_RATE",
    "REFUND_FEE_RATE",
    "LOAD_BALANCE_STRATEGY",
    "PRODUCT_NAME_PREFIX",
    "PRODUCT_NAME_SUFFIX",
    "PAYMENT_HELP_IMAGE_URL",
    "PAYMENT_HELP_TEXT",
    "CANCEL_RATE_LIMIT_ENABLED",
    "CANCEL_RATE_LIMIT_MAX",
    "CANCEL_RATE_LIMIT_WINDOW",
    "CANCEL_RATE_LIMIT_UNIT",
    "CANCEL_RATE_LIMIT_WINDOW_MODE",
    "ALIPAY_FORCE_QRCODE",
    "ALIPAY_MOBILE_PRECREATE_DEEP_LINK",
];
pub type Inputs = BTreeMap<String, String>;

fn value<'a>(inputs: &'a Inputs, key: &str) -> &'a str {
    inputs.get(key).map_or("", String::as_str)
}
pub fn public_enabled(inputs: &Inputs) -> bool {
    let visible = value(inputs, "payment_user_visible");
    value(inputs, "payment_enabled") == "true" && (visible.trim().is_empty() || visible == "true")
}

pub(crate) fn base_method(raw: &str) -> &str {
    match raw.trim() {
        "card" | "link" => "stripe",
        s if s.starts_with("alipay") => "alipay",
        s if s.starts_with("wxpay") => "wxpay",
        s => s,
    }
}

pub fn sensitive_provider_field(provider: &str, name: &str) -> bool {
    let fields: &[&str] = match provider {
        "easypay" => &["pkey"],
        "alipay" => &["privatekey", "publickey", "alipaypublickey"],
        "wxpay" => &["privatekey", "apiv3key", "publickey"],
        "stripe" => &["secretkey", "webhooksecret"],
        "airwallex" => &["apikey", "webhooksecret"],
        _ => &[],
    };
    fields.iter().any(|k| name.eq_ignore_ascii_case(k))
}

fn methods(raw: &str) -> Option<Vec<&str>> {
    let mut out = vec![];
    let mut seen = HashSet::new();
    for s in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let m = base_method(s);
        if seen.insert(m) {
            out.push(m);
        }
    }
    (!out.is_empty()).then_some(out)
}
fn env_override(raw: Option<&str>, fallback: bool) -> bool {
    match raw.map(str::trim) {
        Some("1" | "t" | "T" | "TRUE" | "true" | "True") => true,
        Some("0" | "f" | "F" | "FALSE" | "false" | "False") => false,
        _ => fallback,
    }
}
// Go's config reader accepts decimal text and falls back to a per-field default for
// malformed settings. Keep ordinary decimal values exact. This DTO never computes fees.
fn decimal(raw: &str, default: i64) -> Result<Number> {
    let unsigned = raw.trim_start_matches(['-', '+']);
    ensure!(
        !unsigned.starts_with("0x") && !unsigned.starts_with("0X"),
        "hexadecimal payment display setting requires review"
    );
    let bytes = raw.as_bytes();
    let mut digits = raw.to_owned();
    if raw.contains('_') {
        if !bytes.iter().enumerate().all(|(i, b)| {
            *b != b'_'
                || (i > 0
                    && bytes[i - 1].is_ascii_digit()
                    && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        }) {
            return Ok(default.into());
        }
        digits.retain(|c| c != '_');
    }
    let Ok(float) = digits.parse::<f64>() else {
        return Ok(default.into());
    };
    ensure!(
        !matches!(
            unsigned.to_ascii_lowercase().as_str(),
            "inf" | "infinity" | "nan"
        ),
        "non-finite payment display setting"
    );
    if float.is_infinite() {
        return Ok(default.into());
    } // Go's ParseFloat returns ErrRange.
    if float == 0.0 {
        return Ok(0.into());
    }
    let unsigned = digits.trim_start_matches(['-', '+']);
    let (mantissa, exp) = unsigned.split_at(unsigned.find(['e', 'E']).unwrap_or(unsigned.len()));
    let (whole, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let whole = whole.trim_start_matches('0');
    let mut normalized = String::new();
    if digits.starts_with('-') {
        normalized.push('-');
    }
    normalized.push_str(if whole.is_empty() { "0" } else { whole });
    if !frac.is_empty() {
        normalized.push('.');
        normalized.push_str(frac);
    }
    normalized.push_str(exp);
    normalized
        .parse()
        .context("invalid payment display setting")
}
pub(crate) fn valid_publishable_key(pk: &str) -> bool {
    pk.is_empty()
        || pk
            .strip_prefix("pk_live_")
            .or_else(|| pk.strip_prefix("pk_test_"))
            .is_some_and(|suffix| {
                !suffix.is_empty()
                    && suffix
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
}

pub fn display(
    inputs: &Inputs,
    pk: &str,
    tiers: Value,
    deep_link_override: Option<&str>,
) -> Result<Value> {
    ensure!(
        inputs.keys().all(|k| INPUTS.contains(&k.as_str())),
        "unexpected payment setting"
    );
    ensure!(
        valid_publishable_key(pk),
        "unrecognized Stripe publishable key"
    );
    let v = |k| value(inputs, k);
    let flag = |k| v(k) == "true";
    let integer = |k, d| v(k).parse::<i64>().unwrap_or(d);
    let raw_rate = v("SUBSCRIPTION_USD_TO_CNY_RATE");
    let rate = if raw_rate
        .parse::<f64>()
        .is_ok_and(|n| !n.is_finite() || n < 0.0)
    {
        0.into()
    } else {
        decimal(raw_rate, 0)?
    };
    let mut cfg = json!({"enabled":flag("payment_enabled"),"subscription_enabled":!matches!(v("subscription_enabled").trim().to_ascii_lowercase().as_str(),"false"|"0"|"off"|"disabled"),
        "min_amount":decimal(v("MIN_RECHARGE_AMOUNT"),1)?,"max_amount":decimal(v("MAX_RECHARGE_AMOUNT"),0)?,"daily_limit":decimal(v("DAILY_RECHARGE_LIMIT"),0)?,
        "order_timeout_minutes":integer("ORDER_TIMEOUT_MINUTES",30),"max_pending_orders":integer("MAX_PENDING_ORDERS",3),"enabled_payment_types":methods(v("ENABLED_PAYMENT_TYPES")),
        "balance_disabled":flag("BALANCE_PAYMENT_DISABLED"),"balance_recharge_multiplier":1,"recharge_bonus_tiers":tiers,"subscription_usd_to_cny_rate":if rate.as_f64().is_some_and(|n|n<0.0){0.into()}else{rate},
        "recharge_fee_rate":decimal(v("RECHARGE_FEE_RATE"),0)?,"refund_fee_rate":decimal(v("REFUND_FEE_RATE"),3)?,"load_balance_strategy":if v("LOAD_BALANCE_STRATEGY").is_empty(){"round-robin"}else{v("LOAD_BALANCE_STRATEGY")},
        "product_name_prefix":v("PRODUCT_NAME_PREFIX"),"product_name_suffix":v("PRODUCT_NAME_SUFFIX"),"help_image_url":v("PAYMENT_HELP_IMAGE_URL"),"help_text":v("PAYMENT_HELP_TEXT"),
        "cancel_rate_limit_enabled":flag("CANCEL_RATE_LIMIT_ENABLED"),"cancel_rate_limit_max":integer("CANCEL_RATE_LIMIT_MAX",10),"cancel_rate_limit_window":integer("CANCEL_RATE_LIMIT_WINDOW",1),"cancel_rate_limit_unit":v("CANCEL_RATE_LIMIT_UNIT"),"cancel_rate_limit_window_mode":v("CANCEL_RATE_LIMIT_WINDOW_MODE"),
        "alipay_force_qrcode":flag("ALIPAY_FORCE_QRCODE"),"alipay_mobile_precreate_deep_link":env_override(deep_link_override,flag("ALIPAY_MOBILE_PRECREATE_DEEP_LINK"))});
    if !pk.is_empty() {
        cfg["stripe_publishable_key"] = pk.into();
    }
    Ok(cfg)
}

pub fn source_tiers(inputs: &Inputs) -> Result<Value> {
    let raw = value(inputs, "recharge_bonus_percent_tiers");
    if raw.trim() == "null" {
        return Ok(Value::Null);
    }
    Ok(json!(crate::wallet::tier_values(
        crate::wallet::recharge_tiers(raw)?
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn go_display_numbers_do_not_round_decimal_text() {
        for (raw, want) in [
            ("+.00500", "0.00500"),
            ("+0_0012.", "12"),
            ("9999999999.00000001", "9999999999.00000001"),
            ("1e999", "3"),
            ("1e-999", "0"),
            (" 42", "3"),
            ("1__2", "3"),
        ] {
            assert_eq!(decimal(raw, 3).unwrap().to_string(), want);
        }
        for raw in ["NaN", "Infinity", "0x1p2"] {
            assert!(decimal(raw, 3).is_err());
        }
    }
    #[test]
    fn switches_and_tiers_keep_distinct_empty_and_disabled_values() {
        let mut i = Inputs::new();
        assert!(!public_enabled(&i));
        assert_eq!(source_tiers(&i).unwrap(), json!([]));
        i.insert("payment_enabled".into(), "true".into());
        for (raw, expected) in [
            ("", true),
            ("\t\u{3000}", true),
            ("true", true),
            ("True", false),
            (" true ", false),
            ("false", false),
        ] {
            i.insert("payment_user_visible".into(), raw.into());
            assert_eq!(public_enabled(&i), expected);
        }
        i.insert("recharge_bonus_percent_tiers".into(), "null".into());
        i.insert("subscription_enabled".into(), " DiSAbled ".into());
        i.insert("ALIPAY_MOBILE_PRECREATE_DEEP_LINK".into(), "true".into());
        for (raw, expected) in [
            (Some(" 0 "), false),
            (Some("t"), true),
            (Some("n/a"), true),
            (None, true),
        ] {
            let cfg = display(&i, "", source_tiers(&i).unwrap(), raw).unwrap();
            assert_eq!(cfg["alipay_mobile_precreate_deep_link"], expected);
            assert_eq!(cfg["subscription_enabled"], false);
            assert_eq!(cfg["enabled"], true);
            assert!(
                cfg["recharge_bonus_tiers"].is_null()
                    && cfg["enabled_payment_types"].is_null()
                    && cfg.get("stripe_publishable_key").is_none()
            );
        }
        for pk in ["sk_test_notpublic", "pk_live_", "pk_test_with space"] {
            assert!(display(&i, pk, Value::Null, None).is_err());
        }
    }
}
