use super::*;
use rsa::pkcs8::EncodePrivateKey;

#[test]
fn imported_refunds_use_the_original_request_identity() {
    for (request, receipt, first, expected) in [
        ("original", "", true, Some("original")),
        ("original", "original", false, Some("original")),
        ("", "receipt", false, Some("receipt")),
        ("", "receipt", true, None),
        ("original", "different", false, None),
        ("", "", false, None),
    ] {
        assert_eq!(refund::request_identity(request, receipt, first), expected);
    }
}

#[test]
fn refund_recovery_binds_order_request_and_amount() {
    let mut body = json!({"code":"10000","out_trade_no":"order","out_request_no":"refund","refund_amount":"1.25","refund_status":"REFUND_SUCCESS"});
    assert!(refund::matches_refund(&body, "order", "refund", "1.25"));
    for (field, value) in [
        ("out_trade_no", "other"),
        ("out_request_no", "other"),
        ("refund_amount", "1.26"),
    ] {
        let old = body[field].clone();
        body[field] = value.into();
        assert!(!refund::matches_refund(&body, "order", "refund", "1.25"));
        body[field] = old;
    }
}

#[test]
fn close_only_follows_an_unpaid_first_query_for_the_same_order() {
    for (reply, close) in [
        (
            json!({"code":"10000","trade_status":"WAIT_BUYER_PAY","out_trade_no":"site"}),
            true,
        ),
        (
            json!({"code":"40004","sub_code":"ACQ.TRADE_NOT_EXIST"}),
            true,
        ),
        (json!({"code":"40004","sub_code":"ACQ.SYSTEM_ERROR"}), false),
        (
            json!({"code":"10000","trade_status":"WAIT_BUYER_PAY","out_trade_no":"other"}),
            false,
        ),
        (
            json!({"code":"10000","trade_status":"TRADE_FINISHED","out_trade_no":"site"}),
            false,
        ),
    ] {
        assert_eq!(query::should_close(&reply, "site"), close);
    }
}

#[test]
fn query_authenticates_raw_json_and_selects_the_first_parseable_amount() {
    let key = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let raw = r#"{ "code":"10000","trade_status":"TRADE_FINISHED","out_trade_no":"site","trade_no":"gateway","total_amount":"","receipt_amount":"2.50" }"#;
    let signature = STANDARD.encode(
        key.sign(Pkcs1v15Sign::new::<Sha256>(), &Sha256::digest(raw))
            .unwrap(),
    );
    let envelope = format!(r#"{{"alipay_trade_query_response":{raw},"sign":"{signature}"}}"#);
    let verified = verified_body(envelope.as_bytes(), &key.to_public_key(), Operation::Query)
        .ok()
        .unwrap();
    assert_eq!(query::paid_amount(&verified), Some(250_000_000));
    assert!(
        verified_body(
            envelope.replace("2.50", "2.00").as_bytes(),
            &key.to_public_key(),
            Operation::Query
        )
        .is_err()
    );
    assert!(
        verified_body(
            envelope.as_bytes(),
            &key.to_public_key(),
            Operation::Precreate
        )
        .is_err()
    );
}

#[test]
fn redirects_sign_the_exact_fields_sent_to_the_browser() {
    let key = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let encoded = STANDARD.encode(key.to_pkcs8_der().unwrap().as_bytes());
    let parsed = private_key(&encoded).ok().expect("synthetic private key");
    let fields = signed(
        &parsed,
        "app",
        "alipay.trade.wap.pay",
        json!({"subject":"A & B","total_amount":"1.25"}),
        "",
        "https://panel.example.test/result",
    )
    .ok()
    .expect("signed redirect");
    let pairs: BTreeMap<String, String> = form_urlencoded::parse(fields.as_bytes())
        .into_owned()
        .collect();
    assert_eq!(pairs["method"], "alipay.trade.wap.pay");
    let sig = STANDARD.decode(&pairs["sign"]).unwrap();
    let data = pairs
        .iter()
        .filter(|(k, _)| k.as_str() != "sign")
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    key.to_public_key()
        .verify(Pkcs1v15Sign::new::<Sha256>(), &Sha256::digest(data), &sig)
        .unwrap();
}
