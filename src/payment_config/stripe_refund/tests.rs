use super::*;

#[test]
fn submission_and_recovery_identify_one_partial_refund() {
    let call = StripeRefund {
        payment_intent: "pi_fixture",
        request_id: "refund-first",
        amount: "2.31",
        currency: "cny",
    };
    let client = Client::new();
    let create = call.request(&client, "fixture", None).unwrap();
    let replay = call.request(&client, "fixture", Some("  ")).unwrap();
    assert_eq!(create.headers()["Idempotency-Key"], "re-refund-first");
    assert_eq!(create.method(), reqwest::Method::POST);
    assert_eq!(create.url().as_str(), "https://api.stripe.com/v1/refunds");
    assert_eq!(
        create.body().unwrap().as_bytes(),
        replay.body().unwrap().as_bytes()
    );
    assert_eq!(create.headers(), replay.headers());
    assert_eq!(
        create.body().unwrap().as_bytes().unwrap(),
        b"payment_intent=pi_fixture&amount=231&reason=requested_by_customer"
    );
    let retrieve = call
        .request(&client, "fixture", Some("re_fixture"))
        .unwrap();
    assert_eq!(retrieve.method(), reqwest::Method::GET);
    assert_eq!(
        retrieve.url().as_str(),
        "https://api.stripe.com/v1/refunds/re_fixture"
    );
    assert!(retrieve.body().is_none());
    let second = StripeRefund {
        request_id: "refund-second",
        ..call
    };
    assert_ne!(
        second.request(&client, "fixture", None).unwrap().headers()["Idempotency-Key"],
        create.headers()["Idempotency-Key"]
    );
}

#[test]
fn stripe_minor_units_match_payment_currency_precision() {
    for (amount, currency, expected) in [
        ("2.31", "", Some(231)),
        ("2.003", "KWD", Some(2003)),
        ("20.00", "JPY", Some(20)),
        ("2.50", "JPY", None),
        ("20", "ISK", Some(2000)),
        ("20.5", "UGX", None),
        ("1.234", "USD", None),
        ("2", "bad-code", None),
        ("0", "CNY", None),
    ] {
        assert_eq!(minor_units(amount, currency).ok(), expected);
    }
    assert_eq!(status("canceled"), RefundStatus::Failed);
    assert_eq!(status("succeeded"), RefundStatus::Succeeded);
    assert_eq!(status("requires_action"), RefundStatus::Pending);
}
