use super::*;

#[test]
fn only_h5_merchant_denial_offers_the_checkout_fallback() {
    let denied =
        br#"{"code":"NO_AUTH","message":"wxpay h5 payments are not authorized for this merchant"}"#;
    match rejection(H5_PREPAY, denied) {
        Error::PaymentChannel(status, reason, _, metadata) => {
            assert_eq!(status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(reason, "WECHAT_H5_NOT_AUTHORIZED");
            assert_eq!(metadata, json!({"action":"open_in_wechat_or_scan_qr"}));
        }
        _ => panic!("missing H5 checkout action"),
    }
    for (path, body) in [
        (H5_PREPAY, b"invalid signature".as_slice()),
        ("/v3/pay/transactions/native", denied),
    ] {
        assert!(matches!(
            rejection(path, body),
            Error::OrderCreate(_, "PAYMENT_GATEWAY_ERROR", _)
        ));
    }
}

#[test]
fn jsapi_selects_the_official_account_and_preserves_checkout_return_path() {
    let cfg: Input =
        serde_json::from_value(json!({"config":{"appId":" base ","mpAppId":" mp "}})).unwrap();
    assert_eq!(jsapi_app(&cfg), "mp");
    let cfg: Input = serde_json::from_value(json!({"config":{"appId":" base "}})).unwrap();
    assert_eq!(jsapi_app(&cfg), "base");
    assert_eq!(
        oauth_redirect("https://panel.example.test/payment?plan=1#frag"),
        "/purchase?plan=1"
    );
    assert_eq!(
        oauth_redirect("https://panel.example.test//elsewhere"),
        "/purchase"
    );
}

#[test]
fn migrated_jsapi_payment_keeps_its_original_app() {
    let config: Input = serde_json::from_value(
        json!({"config":{"appId":"base","mpAppId":" mp ","mchId":"merchant"}}),
    )
    .unwrap();
    let mut doc = json!({"order_type":"balance","currency":"CNY","pay_amount":2,"provider_key":"wxpay","provider_instance_id":"instance","out_trade_no":"order","payment_trade_no":"channel",
        "__archive_v1":{"provider_snapshot":{"merchant_app_id":"mp","merchant_id":"merchant","currency":"CNY"}}});
    let mut paid = json!({"trade_state":"SUCCESS","appid":"mp","mchid":"merchant","out_trade_no":"order","transaction_id":"channel","amount":{"total":200,"currency":"CNY"}});
    assert!(matches_app(&config, paid["appid"].as_str()));
    assert!(query::confirmed(&doc, &paid).is_ok());
    assert_eq!(
        refund::Order::bind(&doc, "instance", &config)
            .ok()
            .unwrap()
            .app,
        "mp"
    );
    paid["appid"] = "base".into();
    assert!(matches_app(&config, paid["appid"].as_str()));
    assert!(query::confirmed(&doc, &paid).is_err());
    doc["__archive_v1"]["provider_snapshot"]["merchant_app_id"] = "other".into();
    assert!(refund::Order::bind(&doc, "instance", &config).is_err());
    assert!(!matches_app(&config, Some("other")));
    assert!(!matches_app(&config, None));
}

#[test]
fn refund_checks_the_original_amount_and_stable_identity() {
    use crate::payment_config::stripe_refund::RefundStatus;
    let order = refund::Order {
        merchant: "merchant".into(),
        app: "app".into(),
        external: "site".into(),
        trade: "wx".into(),
    };
    let body = json!({"out_trade_no":"site","transaction_id":"wx","out_refund_no":"attempt","amount":{"total":325,"refund":125,"currency":"CNY"},"status":"SUCCESS"});
    let receipt = order.receipt(&body, "attempt", 125).ok().unwrap();
    assert_eq!(receipt.status, RefundStatus::Succeeded);
    assert!(order.receipt(&body, "different", 125).is_err());
    assert!(order.receipt(&body, "attempt", 126).is_err());
    let mut bad = body;
    bad["transaction_id"] = "other".into();
    assert!(order.receipt(&bad, "attempt", 125).is_err());
    for (cents, request, saved, submit, query) in [
        (125, "", "", "site-refund-125", "site-refund-125"),
        (5, "", " saved ", "site-refund-005", "saved"),
        (125, " request ", " saved ", "request", "saved"),
        (125, "request", "", "request", "request"),
    ] {
        let ids = refund::RefundIds::new(" site ", cents, request, saved);
        assert_eq!((ids.submit.as_str(), ids.query.as_str()), (submit, query));
    }
}

#[test]
fn close_checks_the_unpaid_order_identity_and_accepts_an_empty_ack() {
    let doc = json!({"out_trade_no":"site","__archive_v1":{"provider_snapshot":{"merchant_app_id":"app","merchant_id":"merchant"}}});
    let mut body =
        json!({"out_trade_no":"site","appid":"app","mchid":"merchant","trade_state":"NOTPAY"});
    assert!(query::closable(&doc, &body));
    body["mchid"] = "other".into();
    assert!(!query::closable(&doc, &body));
    body["mchid"] = "merchant".into();
    body["trade_state"] = "SUCCESS".into();
    assert!(!query::closable(&doc, &body));
    assert!(response_body(reqwest::StatusCode::NO_CONTENT, b"").is_ok());
    assert!(response_body(reqwest::StatusCode::OK, b"").is_err());
}

#[test]
fn paid_transaction_matches_original_order_and_merchant() {
    let doc = json!({"order_type":"balance","out_trade_no":"site","payment_trade_no":"site","pay_amount":3.25,"currency":"CNY","__archive_v1":{"provider_snapshot":{"merchant_app_id":"app","merchant_id":"merchant","currency":"CNY"}}});
    let body = json!({"out_trade_no":"site","transaction_id":"upstream","appid":"app","mchid":"merchant","trade_state":"SUCCESS","amount":{"total":325,"currency":"CNY"}});
    assert_eq!(query::confirmed(&doc, &body).ok(), Some((325, "upstream")));
    for (k, v) in [
        ("out_trade_no", "other"),
        ("appid", "other"),
        ("mchid", "other"),
        ("trade_state", "NOTPAY"),
    ] {
        let mut bad = body.clone();
        bad[k] = v.into();
        assert!(query::confirmed(&doc, &bad).is_err());
    }
    let mut wrong = body.clone();
    wrong["amount"]["total"] = 300.into();
    assert!(query::confirmed(&doc, &wrong).is_err());
    wrong = body;
    wrong["amount"]["currency"] = "USD".into();
    assert!(query::confirmed(&doc, &wrong).is_err());
}

#[test]
fn h5_return_preserves_resume_token_and_replaces_order_fields() {
    let h5 = redirect(
        "https://wx.example.test/pay?k=v",
        "https://panel.example.test/payment/result?resume_token=token&out_trade_no=old#fragment",
        "site",
        "wxpay",
    )
    .ok()
    .unwrap();
    let parsed = reqwest::Url::parse(&h5).unwrap();
    let (_, ret) = parsed
        .query_pairs()
        .find(|(k, _)| k == "redirect_url")
        .unwrap();
    let url = reqwest::Url::parse(&ret).unwrap();
    assert!(url.fragment().is_none());
    let pairs: Vec<_> = url.query_pairs().collect();
    assert_eq!(pairs.iter().filter(|(k, _)| k == "out_trade_no").count(), 1);
    assert!(
        pairs
            .iter()
            .any(|(k, v)| k == "out_trade_no" && v == "site")
    );
    assert!(
        pairs
            .iter()
            .any(|(k, v)| k == "resume_token" && v == "token")
    );
}
