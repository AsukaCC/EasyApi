use super::provider_binding::{imported_currency, resolve};
use super::{Error, Record, Result, Store};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use zeroize::Zeroizing;

#[derive(Deserialize)]
struct Intent {
    id: String,
    amount: i64,
    status: String,
    currency: String,
    metadata: std::collections::BTreeMap<String, String>,
}

async fn retrieve(client: &reqwest::Client, trade: &str, secret: &str) -> Option<Intent> {
    let mut response = client
        .get(format!("https://api.stripe.com/v1/payment_intents/{trade}"))
        .bearer_auth(secret)
        .send()
        .await
        .ok()?;
    if response.status() != StatusCode::OK {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 256 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).ok()
}

pub(super) async fn refresh(store: &Store, result: &Value, zone: chrono_tz::Tz) -> Result<bool> {
    if result["status"] == "PAID" && result["order_type"] == "balance" {
        return super::fulfillment::credit(store, result["id"].as_str().ok_or(Error::Data)?).await;
    }
    if !matches!(
        result["status"].as_str(),
        Some("PENDING" | "EXPIRED" | "PAID")
    ) {
        return Ok(false);
    }
    let mut tx = store.0.begin().await?;
    let row = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
        .bind(result["id"].as_str())
        .fetch_one(&mut *tx)
        .await?;
    let doc = row.open_internal(store)?;
    if doc["status"] == "PAID" && doc["order_type"] == "subscription" {
        let archive = &doc["__archive_v1"];
        let confirmed = archive["easypay_payment_confirmed"] == true
            || archive["alipay_payment_confirmed"] == true
            || archive["wxpay_payment_confirmed"] == true
            || archive["stripe_payment_confirmed"] == true
            || archive["airwallex_payment_confirmed"] == true;
        if !confirmed || imported_currency(&doc).is_none() {
            return Ok(false);
        }
        tx.commit().await?;
        return super::fulfillment::confirmed_payment(store, &row.id, Some(zone)).await;
    }
    if !matches!(doc["status"].as_str(), Some("PENDING" | "EXPIRED")) {
        return Ok(true);
    }
    tx.commit().await?;
    Ok(matches!(
        check_provider(store, &doc, false, Some(zone)).await?,
        Check::Paid
    ))
}

pub(super) async fn check_before_closing(
    store: &Store,
    doc: &Value,
    zone: chrono_tz::Tz,
) -> Result<Option<Check>> {
    let local = super::local_gateway_recharge(doc);
    let has_channel = ["payment_type", "payment_trade_no"]
        .iter()
        .any(|key| doc[*key].as_str().is_some_and(|v| !v.is_empty()));
    if !local && (!has_channel || imported_currency(doc).is_none()) {
        return Ok(None);
    }
    let close_unpaid = local || (doc["paid_at"].is_null() && doc["completed_at"].is_null());
    check_provider(store, doc, close_unpaid, Some(zone))
        .await
        .map(Some)
}

pub(super) async fn check_provider(
    store: &Store,
    doc: &Value,
    cancel_unpaid: bool,
    subscription_zone: Option<chrono_tz::Tz>,
) -> Result<Check> {
    if doc["order_type"] == "subscription" && subscription_zone.is_none() {
        return Ok(Check::Unconfirmed);
    }
    if (doc["order_type"] != "balance" || super::provider_binding::imported_order(doc))
        && imported_currency(doc).is_none()
    {
        return Ok(Check::Unconfirmed);
    }
    let binding = {
        let mut db = store.0.acquire().await?;
        resolve(store, &mut db, doc).await?
    };
    match binding
        .as_ref()
        .map(|(key, id)| (key.as_str(), id.as_str()))
    {
        Some(("alipay", id)) => {
            super::alipay::check_paid(store, doc, id, cancel_unpaid, subscription_zone).await
        }
        Some(("wxpay", id)) => {
            super::wxpay::check_paid(store, doc, id, cancel_unpaid, subscription_zone).await
        }
        Some(("stripe", id)) => {
            check_stripe(store, doc, id, cancel_unpaid, subscription_zone).await
        }
        Some(("airwallex", id)) => {
            super::airwallex::check_paid(store, doc, id, cancel_unpaid, subscription_zone).await
        }
        Some(("easypay", id)) => {
            super::easypay::check_paid(store, doc, id, subscription_zone).await
        }
        _ => Ok(Check::Unconfirmed),
    }
}

pub(super) enum Check {
    Paid,
    PaidMismatch,
    Unpaid(&'static str, String),
    QueryFailed(&'static str, String),
    Unconfirmed,
}

impl Intent {
    fn same_order(&self, doc: &Value, trade: &str) -> bool {
        self.id.starts_with("pi_")
            && self
                .id
                .bytes()
                .all(|c| c == b'_' || c.is_ascii_alphanumeric())
            && (self.id == trade
                || (super::provider_binding::imported_order(doc)
                    && doc["out_trade_no"] == trade
                    && super::provider_binding::matches_trade(doc, &self.id)))
            && self
                .metadata
                .get("orderId")
                .is_some_and(|id| doc["out_trade_no"] == id.as_str())
    }

    fn cancelable(&self, doc: &Value, trade: &str) -> bool {
        self.same_order(doc, trade) && !matches!(self.status.as_str(), "succeeded" | "canceled")
    }
}

// Stripe and Airwallex first query the recorded intent ID. Older orders
// sometimes store only the merchant order number.
pub(super) fn intent_reference(doc: &Value) -> Option<&str> {
    ["payment_trade_no", "out_trade_no"]
        .into_iter()
        .filter_map(|key| doc[key].as_str().map(str::trim))
        .find(|s| !s.is_empty())
}

async fn check_stripe(
    store: &Store,
    doc: &Value,
    instance: &str,
    cancel_unpaid: bool,
    zone: Option<chrono_tz::Tz>,
) -> Result<Check> {
    let Some(trade) = intent_reference(doc).filter(|s| {
        s.bytes()
            .all(|b| b == b'_' || b == b'-' || b.is_ascii_alphanumeric())
    }) else {
        return Ok(Check::Unconfirmed);
    };
    let mut tx = store.0.begin().await?;
    let secret = crate::user_directory::provider_directory::managed::stripe_order_secret(
        store, &mut tx, instance,
    )
    .await?;
    tx.commit().await?;
    let Some(secret) = secret else {
        return Ok(Check::Unconfirmed);
    };
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| Error::OrderUnavailable)?;
    let Some(mut intent) = retrieve(&client, trade, &secret).await else {
        return Ok(Check::QueryFailed("stripe", instance.to_owned()));
    };
    if intent.status == "succeeded" && intent.amount <= 0 {
        let Some(retry) = retrieve(&client, trade, &secret).await else {
            return Ok(Check::PaidMismatch);
        };
        if retry.status != "succeeded" {
            return Ok(Check::PaidMismatch);
        }
        intent = retry;
    }
    if intent.status != "succeeded" {
        let unpaid = intent.same_order(doc, trade)
            && matches!(
                intent.status.as_str(),
                "requires_payment_method"
                    | "requires_confirmation"
                    | "requires_action"
                    | "canceled"
            );
        if cancel_unpaid
            && (super::local_gateway_recharge(doc) || unpaid)
            && intent.cancelable(doc, trade)
        {
            let _ = client
                .post(format!(
                    "https://api.stripe.com/v1/payment_intents/{}/cancel",
                    intent.id
                ))
                .bearer_auth(secret.as_str())
                .send()
                .await;
        }
        if unpaid {
            return Ok(Check::Unpaid("stripe", instance.to_owned()));
        }
        return Ok(Check::Unconfirmed);
    }
    if !intent.same_order(doc, trade) {
        return Ok(Check::PaidMismatch);
    }
    let Some(amount) = stripe_receipt(doc, intent.amount, &intent.currency) else {
        return Ok(Check::PaidMismatch);
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if !resolve(store, &mut tx, doc)
        .await?
        .is_some_and(|(key, id)| key == "stripe" && id == instance)
    {
        return Ok(Check::PaidMismatch);
    }
    let changed = store
        .mark_provider_paid(&mut tx, doc, amount, &intent.id, "stripe")
        .await?;
    tx.commit().await?;
    if changed {
        super::fulfillment::confirmed_payment(store, doc["id"].as_str().ok_or(Error::Data)?, zone)
            .await?;
    }
    Ok(Check::Paid)
}

pub(super) fn stripe_receipt(
    doc: &Value,
    minor: i64,
    currency: &str,
) -> Option<serde_json::Number> {
    let code = currency.trim().to_ascii_uppercase();
    if minor <= 0 {
        return None;
    }
    let (scale, multiplier) = crate::payment_config::stripe_refund::refund_currency_unit(&code);
    // ISK and UGX use two API decimal places even though new orders use whole units.
    let api_scale = if multiplier == 100 { 2 } else { scale };
    let amount = crate::groups::point_number(i128::from(minor), api_scale as usize);
    checked_receipt(doc, amount.as_str(), &code)
}

pub(super) fn positive_receipt(raw: &str) -> Option<(serde_json::Number, bigdecimal::BigDecimal)> {
    if raw.len() > 128 {
        return None;
    }
    let number = raw.parse::<serde_json::Number>().ok()?;
    let paid = number.as_str().parse::<bigdecimal::BigDecimal>().ok()?;
    (paid > 0 && paid.fractional_digit_count().unsigned_abs() <= 128).then_some((number, paid))
}

pub(super) fn checked_receipt(
    doc: &Value,
    raw: &str,
    currency: &str,
) -> Option<serde_json::Number> {
    let code = currency.trim().to_ascii_uppercase();
    let imported = super::provider_binding::imported_order(doc);
    if imported {
        if imported_currency(doc).as_deref() != Some(code.as_str()) {
            return None;
        }
    } else if doc["order_type"] != "balance"
        || code != "CNY"
        || doc["currency"] != "CNY"
        || doc["__archive_v1"]["provider_snapshot"]["currency"] != "CNY"
    {
        return None;
    }
    // Keep the amount reported by the provider. The tolerance applies to the
    // difference, not to an amount rounded before comparing it with the order.
    let expected_cents =
        crate::groups::point_units(doc["pay_amount"].as_number()?.as_str(), 2).ok()?;
    if expected_cents <= 0 {
        return None;
    }
    let (number, paid) = positive_receipt(raw)?;
    let expected = bigdecimal::BigDecimal::new(expected_cents.into(), 2);
    let (scale, _) = crate::payment_config::stripe_refund::refund_currency_unit(&code);
    let tolerance = if doc["order_type"] == "balance" && scale == 3 {
        bigdecimal::BigDecimal::new(5.into(), 4)
    } else {
        bigdecimal::BigDecimal::new(1.into(), 2)
    };
    ((paid - expected).abs() <= tolerance).then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrated_receipts_use_provider_units_and_the_original_currency() {
        for (ccy, minor, major, expected) in [
            ("JPY", 3, "3", true),
            ("ISK", 300, "3", true),
            ("UGX", 3, "0.03", false),
            ("USD", 299, "2.99", true),
            ("USD", 298, "2.98", false),
            ("KWD", 3010, "3.01", true),
            ("KWD", 3011, "3.011", false),
            ("KWD", 3005, "3.005", true),
        ] {
            let mut doc = serde_json::json!({"order_type":"subscription","wallet_only":false,"currency":"","pay_amount":3,
                "__archive_v1":{"source":"old","provider_snapshot":{"currency":ccy}}});
            assert_eq!(
                stripe_receipt(&doc, minor, ccy)
                    .as_ref()
                    .map(|n| n.as_str()),
                expected.then_some(major)
            );
            assert_eq!(checked_receipt(&doc, major, ccy).is_some(), expected);
            doc["__archive_v1"]["source_currency"] = "EUR".into();
            assert!(stripe_receipt(&doc, minor, ccy).is_none());
        }
    }

    #[test]
    fn migrated_balance_uses_the_original_currency_and_its_minor_unit_tolerance() {
        let mut doc = serde_json::json!({"order_type":"balance","wallet_only":false,"currency":"KWD","pay_amount":3,
            "__archive_v1":{"source":"old","provider_snapshot":{"currency":" kwd "}}});
        for (raw, accepted) in [
            ("2.9995", true),
            ("3.0005", true),
            ("3.00050001", false),
            ("2.99949999", false),
        ] {
            assert_eq!(checked_receipt(&doc, raw, "KWD").is_some(), accepted);
        }
        assert!(stripe_receipt(&doc, 3001, "KWD").is_none());
        assert!(stripe_receipt(&doc, 3000, "KWD").is_some());
        assert!(stripe_receipt(&doc, 300, "USD").is_none());
        doc["currency"] = "USD".into();
        assert!(stripe_receipt(&doc, 300, "USD").is_none());
        doc["__archive_v1"]["provider_snapshot"] = serde_json::json!({});
        assert!(stripe_receipt(&doc, 299, "USD").is_some());
        assert!(stripe_receipt(&doc, 298, "USD").is_none());
        doc["currency"] = "ISK".into();
        assert!(stripe_receipt(&doc, 301, "ISK").is_some());
        doc["wallet_only"] = true.into();
        assert!(stripe_receipt(&doc, 300, "ISK").is_none());
    }

    #[test]
    fn cancel_only_matching_unpaid_intents() {
        let doc = serde_json::json!({"out_trade_no":"order"});
        let mut intent = Intent {
            id: "pi_test".into(),
            amount: 100,
            status: "requires_payment_method".into(),
            currency: "cny".into(),
            metadata: [("orderId".into(), "order".into())].into(),
        };
        assert!(intent.cancelable(&doc, "pi_test"));
        assert!(!intent.cancelable(&doc, "pi_other"));
        assert!(!intent.cancelable(&serde_json::json!({"out_trade_no":"other"}), "pi_test"));
        for state in ["succeeded", "canceled"] {
            intent.status = state.into();
            assert!(!intent.cancelable(&doc, "pi_test"));
        }
    }
}
