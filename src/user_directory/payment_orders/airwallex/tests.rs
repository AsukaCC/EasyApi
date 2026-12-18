use super::*;

#[test]
fn refund_reconciles_zero_and_three_decimal_currencies() {
    for (currency, amount, units) in [("JPY", "126", 126), ("KWD", "1.126", 1126)] {
        let body = json!({"id":"receipt","currency":currency,"amount":amount,"status":"SETTLED"});
        assert!(refund::receipt(&body, "receipt", "intent", "request", units, currency).is_ok());
        assert!(
            refund::receipt(&body, "receipt", "intent", "request", units + 1, currency).is_err()
        );
    }
}

#[test]
fn refund_uses_stable_request_id_and_matches_saved_receipt() {
    use crate::payment_config::stripe_refund::RefundStatus;
    let request = deterministic_id(&["refund", "intent", "request"]).to_string();
    assert_eq!(request, "e0f5b99f-c93e-4581-b9f3-f91969b560c9");
    let mut body = json!({"id":"refund-id","request_id":request,"payment_intent_id":"intent","amount":"3.25","currency":"CNY","status":"SETTLED"});
    assert_eq!(
        refund::receipt(&body, "refund-id", "intent", &request, 325, "CNY")
            .ok()
            .unwrap()
            .status,
        RefundStatus::Succeeded
    );
    assert!(refund::receipt(&body, "another-id", "intent", &request, 325, "CNY").is_err());
    assert!(refund::receipt(&body, "refund-id", "intent", &request, 425, "CNY").is_err());
    body["status"] = "ACCEPTED".into();
    assert_eq!(
        refund::receipt(&body, "refund-id", "intent", &request, 325, "CNY")
            .ok()
            .unwrap()
            .status,
        RefundStatus::Pending
    );
}

#[test]
fn webhook_signature_covers_exact_bytes_and_timestamp() {
    use hmac::{Hmac, Mac};
    let stamp = "1770000000000";
    let body = br#"{ "name": "payment_intent.succeeded" }"#;
    let mut mac = Hmac::<Sha256>::new_from_slice(b"synthetic").unwrap();
    mac.update(stamp.as_bytes());
    mac.update(body);
    let sig = hex::encode_upper(mac.finalize().into_bytes());
    let now = stamp.parse::<i64>().unwrap();
    assert!(notification::verified(
        "synthetic",
        stamp,
        &sig,
        body,
        now + 300000
    ));
    assert!(!notification::verified(
        "synthetic",
        stamp,
        &sig,
        body,
        now + 300001
    ));
    assert!(!notification::verified(
        "synthetic",
        stamp,
        &sig,
        b"{}",
        now
    ));
    assert!(!notification::verified("another", stamp, &sig, body, now));
}

#[test]
fn paid_intent_requires_original_order_currency_and_amount() {
    let doc = json!({"order_type":"balance","out_trade_no":"site","payment_trade_no":"int_123","pay_amount":3.25,"currency":"CNY","__archive_v1":{"provider_snapshot":{"currency":"CNY"}}});
    let mut body = json!({"id":"int_123","merchant_order_id":"site","amount":"3.25","currency":"CNY","status":"SUCCEEDED"});
    assert_eq!(
        query::confirmed(&doc, &body).ok(),
        Some("3.25".parse().unwrap())
    );
    for (key, wrong) in [
        ("id", "other"),
        ("merchant_order_id", "other"),
        ("currency", "USD"),
        ("status", "CANCELLED"),
        ("amount", "3.27"),
    ] {
        let mut mismatch = body.clone();
        mismatch[key] = wrong.into();
        assert!(query::confirmed(&doc, &mismatch).is_err());
    }
    body["amount"] = json!(3.25);
    assert_eq!(
        query::confirmed(&doc, &body).ok(),
        Some("3.25".parse().unwrap())
    );
}

#[test]
fn checkout_uses_the_original_idempotency_key_and_exact_amount() {
    let amount: serde_json::Number = "3.25".parse().unwrap();
    let body = payload("example", &amount, "CNY", "", "").ok().unwrap();
    assert_eq!(body["request_id"], "b7665740-b9ab-40b7-b3a3-80748c261a42");
    assert_eq!(body["amount"].as_number().unwrap().as_str(), "3.25");
    assert_eq!(body["metadata"]["order_id"], "example");
    assert!(body.get("return_url").is_none() && body.get("descriptor").is_none());
}
