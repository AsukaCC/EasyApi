use super::super::{
    Error, Result, Store, balance_write::read_config, payment_owner_role, payment_plans,
};
use crate::decimal::Decimal;
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{StatusCode, request::Parts},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Number, Value};
use sqlx::SqliteConnection;
use std::cmp::Ordering;

#[derive(Deserialize)]
pub(in crate::user_directory) struct Input {
    amount: Option<Number>,
    principal_amount: Option<Number>,
    order_type: Option<String>,
    payment_type: Option<String>,
    plan_id: Option<String>,
    use_balance: Option<bool>,
    wechat_resume_token: Option<String>,
    openid: Option<String>,
    payment_source: Option<String>,
    return_url: Option<String>,
    is_mobile: Option<bool>,
}

fn magnitude(value: &Number) -> Result<Decimal> {
    Decimal::magnitude(value).ok_or(Error::Protected("INVALID_AMOUNT", "invalid amount"))
}

fn compare(left: &Decimal, right: &Decimal) -> Ordering {
    left.point
        .cmp(&right.point)
        .then_with(|| left.digits.cmp(&right.digits))
}

pub(super) fn cents_text(n: &Number) -> Result<String> {
    let cents = magnitude(n)?.units(2).ok_or(Error::PaymentConfigUnproven)?;
    let sign = if n.as_str().starts_with('-') && cents != 0 {
        "-"
    } else {
        ""
    };
    Ok(format!("{sign}{}.{:02}", cents / 100, cents % 100))
}

fn recharge(amount: &Number, cfg: &Value) -> Result<()> {
    if cfg["balance_disabled"] == true {
        return Err(Error::OrderCreate(
            StatusCode::FORBIDDEN,
            "BALANCE_PAYMENT_DISABLED",
            "balance recharge has been disabled",
        ));
    }
    let d = magnitude(amount)?;
    if d.digits.is_empty() || amount.as_str().starts_with('-') {
        return Err(Error::Protected(
            "INVALID_AMOUNT",
            "amount must be a positive number",
        ));
    }
    if d.digits.len() as i64 - d.point > 2 {
        return Err(Error::Protected(
            "INVALID_AMOUNT",
            "CNY recharge amount allows at most 2 decimal places",
        ));
    }
    let min = cfg["min_amount"]
        .as_number()
        .ok_or(Error::PaymentConfigUnproven)?;
    let max = cfg["max_amount"]
        .as_number()
        .ok_or(Error::PaymentConfigUnproven)?;
    for (bound, excluded) in [(min, Ordering::Less), (max, Ordering::Greater)] {
        let limit = magnitude(bound)?;
        if !limit.digits.is_empty()
            && !bound.as_str().starts_with('-')
            && compare(&d, &limit) == excluded
        {
            return Err(Error::RechargeRange(cents_text(min)?, cents_text(max)?));
        }
    }
    Ok(())
}

async fn subscription(
    db: &mut SqliteConnection,
    form: &Input,
    cfg: &Value,
    method: &str,
) -> Result<()> {
    if cfg["subscription_enabled"] != true {
        return Err(Error::OrderCreate(
            StatusCode::FORBIDDEN,
            "SUBSCRIPTION_PAYMENT_DISABLED",
            "subscription purchases have been disabled",
        ));
    }
    if form.use_balance != Some(true) {
        return Err(Error::Protected(
            "SUBSCRIPTION_POINTS_PAYMENT_REQUIRED",
            "subscription orders must be paid fully with platform points",
        ));
    }
    if !method.trim().is_empty() && !method.trim().eq_ignore_ascii_case("wallet") {
        return Err(Error::Protected(
            "SUBSCRIPTION_EXTERNAL_PAYMENT_DISABLED",
            "external or mixed payment is not supported for subscriptions",
        ));
    }
    let id = form
        .plan_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Protected(
            "INVALID_INPUT",
            "subscription order requires a plan",
        ))?;
    payment_plans::ready(db).await?;
    let (status,kind)=sqlx::query_as::<_,(Option<String>,Option<String>)>(
        "SELECT g.status,g.subscription_type FROM admin_payment_plan_catalog p
         LEFT JOIN managed_groups g ON g.id=p.group_id AND g.deleted_at IS NULL WHERE p.id=? AND p.for_sale=1")
        .bind(id).fetch_optional(&mut *db).await?.ok_or(Error::OrderCreate(StatusCode::NOT_FOUND,"PLAN_NOT_AVAILABLE","plan not found or not for sale"))?;
    if status.as_deref() != Some("active") {
        return Err(Error::OrderCreate(
            StatusCode::NOT_FOUND,
            "GROUP_NOT_FOUND",
            "subscription group is no longer available",
        ));
    }
    if kind.as_deref() != Some("subscription") {
        return Err(Error::Protected(
            "GROUP_TYPE_MISMATCH",
            "group is not a subscription type",
        ));
    }
    Ok(())
}

pub(in crate::user_directory) async fn submit(
    State(store): State<Store>,
    request: Parts,
    body: std::result::Result<Json<Input>, JsonRejection>,
    zone: chrono_tz::Tz,
    cycle: std::sync::Arc<std::sync::atomic::AtomicU64>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let (mut owner, _) = payment_owner_role(&store, &mut tx, &request.headers).await?;
    let Json(mut form) =
        body.map_err(|_| Error::Protected("", "Invalid request: invalid payment order"))?;
    let mut amount = form.amount.clone().unwrap_or_else(|| 0.into());
    if form.principal_amount.is_some() && !magnitude(&amount)?.digits.is_empty() {
        return Err(Error::Protected(
            "CONFLICTING_AMOUNT_FIELDS",
            "amount and principal_amount cannot be provided together",
        ));
    }
    if let Some(token) = form
        .wechat_resume_token
        .as_deref()
        .filter(|t| !t.trim().is_empty())
    {
        let keys = &store.1.payment_resume;
        if !keys.available() {
            return Err(Error::OrderCreate(
                StatusCode::SERVICE_UNAVAILABLE,
                "PAYMENT_RESUME_NOT_CONFIGURED",
                "payment resume tokens require a configured signing key",
            ));
        }
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
        let invalid = |msg| Error::Protected("INVALID_WECHAT_PAYMENT_RESUME_TOKEN", msg);
        let claims = keys.verify_wechat(token, now).map_err(invalid)?;
        let requested =
            crate::payment_config::base_method(form.payment_type.as_deref().unwrap_or(""));
        if !requested.is_empty() && requested != claims.pt {
            return Err(invalid("wechat payment resume token payment type mismatch"));
        }
        if !claims.amt.trim().is_empty() {
            amount = claims
                .amt
                .trim()
                .parse::<Number>()
                .ok()
                .filter(|n| {
                    !n.as_str().starts_with('-')
                        && Decimal::magnitude(n).is_some_and(|v| !v.digits.is_empty())
                })
                .ok_or_else(|| invalid("invalid resume amount"))?;
            form.principal_amount = None;
        }
        form.openid = Some(claims.openid);
        form.payment_type = Some(claims.pt);
        form.order_type = Some(claims.ot);
        if !claims.pid.is_empty() {
            form.plan_id = Some(claims.pid)
        }
    }
    let method = crate::payment_config::base_method(form.payment_type.as_deref().unwrap_or(""));
    let mut language = request
        .headers
        .get(axum::http::header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok());
    let cfg = loop {
        let cfg = read_config(&mut tx).await?;
        if cfg["enabled"] != true {
            return Err(Error::OrderCreate(
                StatusCode::FORBIDDEN,
                "PAYMENT_DISABLED",
                "payment system is disabled",
            ));
        }
        match form.order_type.as_deref().unwrap_or("") {
            "" | "balance" => recharge(form.principal_amount.as_ref().unwrap_or(&amount), &cfg)?,
            "subscription" => subscription(&mut tx, &form, &cfg, method).await?,
            _ => {
                return Err(Error::Protected(
                    "INVALID_ORDER_TYPE",
                    "order type must be balance or subscription",
                ));
            }
        }
        super::cancel_limit::check(&store, &mut tx, &owner, &cfg, zone).await?;
        let Some(header) = language.take() else {
            break cfg;
        };
        // A preference is independent of fulfillment. End this transaction
        // before continuing if the write changed data or its outcome is uncertain.
        match Store::remember_mail_locale(&mut tx, &owner, header).await {
            Ok(false) => break cfg,
            Ok(true) => {
                let _ = tx.commit().await;
            }
            Err(_) => {
                let _ = tx.rollback().await;
            }
        }
        tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        (owner, _) = payment_owner_role(&store, &mut tx, &request.headers).await?;
    };
    if form.order_type.as_deref() == Some("subscription") {
        let plan = form.plan_id.as_deref().ok_or(Error::Data)?;
        let (receipt, doc) =
            super::purchase::buy(&store, &mut tx, &owner, plan, &cfg, zone, &request).await?;
        tx.commit().await?;
        super::notice::dispatch(&store, doc, super::notice::Event::Subscription(zone));
        return Ok(super::success(receipt));
    }
    if method.trim().is_empty() {
        return Err(Error::Protected(
            "PAYMENT_METHOD_REQUIRED",
            "payment method is required for the external payment amount",
        ));
    }
    let mut channels = recharge_channels(&mut tx, method).await?;
    let openid = form
        .openid
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let in_wechat = request
        .headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ua| ua.to_ascii_lowercase().contains("micromessenger"));
    let mut mp_app = None;
    if method == "wxpay"
        && (in_wechat || openid.is_some())
        && channels.iter().all(|c| c.provider == "wxpay")
    {
        let expected = store
            .wechat_payment_app(&mut tx)
            .await?
            .ok_or(Error::OrderCreate(
                StatusCode::SERVICE_UNAVAILABLE,
                "WECHAT_PAYMENT_MP_NOT_CONFIGURED",
                "wechat in-app payment requires a complete WeChat MP OAuth credential",
            ))?;
        let mut compatible = Vec::new();
        for channel in channels {
            let instance = channel
                .instance
                .as_ref()
                .ok_or(Error::PaymentConfigUnproven)?;
            let config = super::super::provider_directory::managed::official_checkout(
                &store,
                &mut tx,
                &instance.id.to_string(),
                "wxpay",
            )
            .await?;
            if config
                .as_ref()
                .is_some_and(|c| super::wxpay::jsapi_app(c) == expected)
            {
                compatible.push(channel)
            }
        }
        if compatible.is_empty() {
            return Err(Error::OrderCreate(
                StatusCode::TOO_MANY_REQUESTS,
                "NO_AVAILABLE_INSTANCE",
                "no_available_instance",
            ));
        }
        channels = compatible;
        mp_app = Some(expected);
    }
    let quote = super::pricing::price(form.principal_amount.as_ref().unwrap_or(&amount), &cfg)
        .map_err(|e| match e {
            super::pricing::PricingError::Amount => {
                Error::Protected("INVALID_AMOUNT", "invalid payment amount")
            }
            super::pricing::PricingError::Configuration => Error::PaymentConfigUnproven,
        })?;
    let usage = super::dispatch::usage(&store, &mut tx, method, zone).await?;
    let pay = crate::groups::point_units(quote.pay_amount.as_str(), 2).map_err(|_| Error::Data)?;
    let channel = super::dispatch::select(
        &channels,
        method,
        pay,
        &usage,
        cfg["load_balance_strategy"]
            .as_str()
            .unwrap_or("round-robin"),
        &cycle,
    )?;
    check_currency(&channel.currency)?;
    let instance = channel
        .instance
        .as_ref()
        .ok_or(Error::PaymentConfigUnproven)?;
    let wechat = if channel.provider == "wxpay" {
        super::super::provider_directory::managed::official_checkout(
            &store,
            &mut tx,
            &instance.id.to_string(),
            "wxpay",
        )
        .await?
    } else {
        None
    };
    if channel.provider == "wxpay" && method == "wxpay" && (in_wechat || openid.is_some()) {
        let app = match mp_app {
            Some(app) => app,
            None => store
                .wechat_payment_app(&mut tx)
                .await?
                .ok_or(Error::OrderCreate(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "WECHAT_PAYMENT_MP_NOT_CONFIGURED",
                    "wechat in-app payment requires a complete WeChat MP OAuth credential",
                ))?,
        };
        if wechat
            .as_ref()
            .is_none_or(|c| super::wxpay::jsapi_app(c) != app)
        {
            return Err(Error::OrderCreate(
                StatusCode::TOO_MANY_REQUESTS,
                "NO_AVAILABLE_INSTANCE",
                "selected payment instance is not compatible with the current WeChat OAuth app",
            ));
        }
        if openid.is_none() {
            if !store.1.payment_resume.available() {
                return Err(Error::OrderCreate(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "PAYMENT_RESUME_NOT_CONFIGURED",
                    "payment resume tokens require a configured signing key",
                ));
            }
            let src = request
                .headers
                .get(axum::http::header::REFERER)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let mut q = form_urlencoded::Serializer::new(String::new());
            q.append_pair("amount", quote.principal_amount.as_str())
                .append_pair("order_type", "balance")
                .append_pair("payment_type", method);
            if let Some(plan) = form.plan_id.as_deref().filter(|v| !v.is_empty()) {
                q.append_pair("plan_id", plan);
            }
            q.append_pair("redirect", &super::wxpay::oauth_redirect(src))
                .append_pair("scope", "snsapi_base");
            let mut reply = serde_json::json!({"order_id":"","wallet_amount":0,"wallet_bonus_amount":0,"wallet_recharge_amount":0,"gateway_base_amount":0,"wallet_only":false,"affiliate_rebate_points":0,"status":"","expires_at":"0001-01-01T00:00:00Z","fee_rate":cfg["recharge_fee_rate"],"result_type":"oauth_required","payment_type":method,"currency":"CNY","oauth":{"authorize_url":format!("/api/v1/auth/oauth/wechat/payment/start?{}",q.finish()),"appid":app,"scope":"snsapi_base","redirect_url":"/auth/wechat/payment/callback"}});
            let prices = serde_json::to_value(&quote).map_err(|_| Error::Data)?;
            reply
                .as_object_mut()
                .ok_or(Error::Data)?
                .extend(prices.as_object().ok_or(Error::Data)?.clone());
            reply["amount"] = reply["credited_points"].clone();
            return Ok(super::success(reply));
        }
    }
    // An OAuth handoff creates no order. Apply the user's limits when the
    // resumed request can insert the order under this same writer transaction.
    super::recharge_limit::check(&store, &mut tx, &owner, &quote.principal_amount, &cfg).await?;
    if matches!(
        channel.provider.as_str(),
        "stripe" | "easypay" | "alipay" | "wxpay" | "airwallex"
    ) {
        let secret = if channel.provider == "stripe" {
            super::super::provider_directory::managed::stripe_secret(
                &store,
                &mut tx,
                &instance.id.to_string(),
            )
            .await?
        } else {
            None
        };
        let easy = if channel.provider == "easypay" {
            super::super::provider_directory::managed::easypay_checkout(
                &store,
                &mut tx,
                &instance.id.to_string(),
            )
            .await?
        } else {
            None
        };
        let official = if matches!(channel.provider.as_str(), "alipay" | "airwallex") {
            super::super::provider_directory::managed::official_checkout(
                &store,
                &mut tx,
                &instance.id.to_string(),
                &channel.provider,
            )
            .await?
        } else {
            wechat
        };
        if secret.is_some() || easy.is_some() || official.is_some() {
            let mut opening =
                super::opening::Opening::new(&mut tx, &owner, &cfg, zone, &request).await?;
            opening.set_recharge(method, channel, &quote, &cfg)?;
            match super::return_url::canonical(
                form.return_url.as_deref().unwrap_or(""),
                opening.doc["src_host"].as_str().unwrap_or(""),
                opening.doc["src_url"].as_str().unwrap_or(""),
            ) {
                Ok(Some(url)) => opening.doc["__archive_v1"]["canonical_return_url"] = url.into(),
                Ok(None) => (),
                Err(error) => {
                    opening.doc["status"] = "FAILED".into();
                    opening.save(&store, &mut tx).await?;
                    tx.commit().await?;
                    return Err(error);
                }
            }
            let source = form
                .payment_source
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_lowercase();
            let source = match source.as_str() {
                "" => "hosted_redirect",
                "wechat_in_app" | "wxpay_resume" => "wechat_in_app_resume",
                other => other,
            };
            if easy.is_some() || official.is_some() {
                let mobile = form.is_mobile.unwrap_or_else(|| {
                    let ua = request
                        .headers
                        .get(axum::http::header::USER_AGENT)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    ["mobile", "android", "iphone", "ipad", "ipod"]
                        .iter()
                        .any(|key| ua.contains(key))
                });
                let token = super::resume::issue(&store, &opening.doc);
                if let Some(config) = official {
                    if channel.provider == "airwallex" {
                        let snapshot = &mut opening.doc["__archive_v1"]["provider_snapshot"];
                        snapshot["currency"] = channel.currency.clone().into();
                        let account = config.field("accountId").trim();
                        if !account.is_empty() {
                            snapshot["merchant_id"] = account.into()
                        }
                        opening.save(&store, &mut tx).await?;
                        tx.commit().await?;
                        let receipt = super::airwallex::submit(
                            &store,
                            &config,
                            opening,
                            &instance.payment_mode,
                            source,
                            token,
                        )
                        .await?;
                        return Ok(super::success(receipt));
                    }
                    opening.doc["__archive_v1"]["provider_snapshot"]["merchant_app_id"] =
                        config.field("appId").trim().into();
                    if channel.provider == "wxpay" {
                        if openid.is_some() {
                            opening.doc["__archive_v1"]["provider_snapshot"]["merchant_app_id"] =
                                super::wxpay::jsapi_app(&config).into();
                        }
                        opening.doc["__archive_v1"]["provider_snapshot"]["merchant_id"] =
                            config.field("mchId").trim().into();
                        opening.doc["__archive_v1"]["provider_snapshot"]["currency"] = "CNY".into();
                    }
                    opening.save(&store, &mut tx).await?;
                    tx.commit().await?;
                    if channel.provider == "wxpay"
                        && let Some(openid) = openid
                    {
                        let payload = super::wxpay::jsapi(&config, &opening, &cfg, openid).await;
                        let mut jsapi = None;
                        let details = payload.map(|p| {
                            jsapi = Some(p);
                            (opening.trade.clone(), String::new(), String::new())
                        });
                        let mut receipt = opening
                            .finish_gateway(&store, &instance.payment_mode, source, token, details)
                            .await?;
                        let payload = jsapi.ok_or(Error::Data)?;
                        receipt["result_type"] = "jsapi_ready".into();
                        receipt["jsapi"] = payload.clone();
                        receipt["jsapi_payload"] = payload;
                        return Ok(super::success(receipt));
                    }
                    let details = if channel.provider == "wxpay" {
                        super::wxpay::details(&config, &opening, &cfg, mobile, token.as_deref())
                            .await
                    } else {
                        super::alipay::details(
                            &config,
                            &opening,
                            &cfg,
                            &instance.payment_mode,
                            mobile,
                            token.as_deref(),
                        )
                        .await
                    };
                    let deep_link = channel.provider == "alipay"
                        && mobile
                        && details
                            .as_ref()
                            .is_ok_and(|(_, _, qr)| !qr.trim().is_empty());
                    let mut receipt = opening
                        .finish_gateway(&store, &instance.payment_mode, source, token, details)
                        .await?;
                    if deep_link {
                        receipt["alipay_mobile_precreate_deep_link"] = true.into();
                    }
                    return Ok(super::success(receipt));
                }
                let config = easy.ok_or(Error::PaymentConfigUnproven)?;
                let payment = match super::easypay::Payment::prepare(
                    &config,
                    &mut opening,
                    &cfg,
                    &instance.payment_mode,
                    mobile,
                    token.as_deref(),
                ) {
                    Ok(payment) => payment,
                    Err(error) => {
                        opening.doc["status"] = "FAILED".into();
                        opening.save(&store, &mut tx).await?;
                        tx.commit().await?;
                        return Err(error);
                    }
                };
                opening.save(&store, &mut tx).await?;
                tx.commit().await?;
                return Ok(super::success(
                    opening
                        .finish_gateway(
                            &store,
                            &instance.payment_mode,
                            source,
                            token,
                            payment.details().await,
                        )
                        .await?,
                ));
            }
            let secret = secret.ok_or(Error::PaymentConfigUnproven)?;
            let (client, intent) =
                super::stripe::prepare(&mut opening, &cfg, channel, pay, &secret)?;
            opening.save(&store, &mut tx).await?;
            tx.commit().await?;
            let receipt = super::stripe::submit(
                &store,
                client,
                intent,
                opening,
                pay,
                &instance.payment_mode,
                source,
            )
            .await?;
            return Ok(super::success(receipt));
        }
    }
    if !matches!(
        channel.provider.as_str(),
        "easypay" | "alipay" | "wxpay" | "stripe" | "airwallex"
    ) {
        let mut opening =
            super::opening::Opening::new(&mut tx, &owner, &cfg, zone, &request).await?;
        opening.set_recharge(method, channel, &quote, &cfg)?;
        opening.doc["status"] = "FAILED".into();
        opening.save(&store, &mut tx).await?;
        tx.commit().await?;
        return Err(Error::PaymentChannel(
            StatusCode::SERVICE_UNAVAILABLE,
            "PAYMENT_PROVIDER_MISCONFIGURED",
            "provider_misconfigured",
            serde_json::json!({"provider":channel.provider,"instance_id":instance.id}),
        ));
    }
    Err(Error::OrderCreate(
        StatusCode::SERVICE_UNAVAILABLE,
        "PAYMENT_ORDER_CREATION_UNAVAILABLE",
        "payment order creation is unavailable",
    ))
}

async fn recharge_channels(
    db: &mut SqliteConnection,
    method: &str,
) -> Result<Vec<crate::payment_config::limits::Channel>> {
    use crate::payment_config::limits::{method_currency, supports};
    use serde_json::json;
    let (rows, alipay, wxpay) = payment_plans::member::channels(db).await?;
    let currency = method_currency(&rows, &alipay, &wxpay, method).ok_or_else(|| {
        Error::PaymentChannel(
            StatusCode::SERVICE_UNAVAILABLE,
            "PAYMENT_METHOD_CURRENCY_CONFLICT",
            "payment method has enabled provider instances with mixed currencies",
            json!({"payment_type":method}),
        )
    })?;
    check_currency(currency)?;
    let matching: Vec<_> = if matches!(method, "alipay" | "wxpay") {
        let source = if method == "alipay" { &alipay } else { &wxpay };
        let provider = crate::payment_config::limits::selected_provider(&rows, method, source)
            .map_err(|_| {
                Error::Protected(
                    "INVALID_PAYMENT_VISIBLE_METHOD_SOURCE",
                    if method == "alipay" {
                        "alipay source must be one of the supported payment providers"
                    } else {
                        "wxpay source must be one of the supported payment providers"
                    },
                )
            })?;
        rows.into_iter()
            .filter(|c| c.visible(method) && provider.is_none_or(|p| c.provider.trim() == p))
            .collect()
    } else {
        rows.into_iter().filter(|c| supports(c, method)).collect()
    };
    if matching.is_empty() {
        return Err(Error::PaymentChannel(
            StatusCode::SERVICE_UNAVAILABLE,
            "PAYMENT_GATEWAY_ERROR",
            "method_not_configured",
            json!({"payment_type":method}),
        ));
    }
    Ok(matching)
}

fn check_currency(currency: &str) -> Result<()> {
    if currency == "CNY" {
        return Ok(());
    }
    Err(Error::PaymentChannel(
        StatusCode::BAD_REQUEST,
        "UNSUPPORTED_RECHARGE_CURRENCY",
        "balance recharge only supports CNY",
        serde_json::json!({"currency":currency}),
    ))
}
