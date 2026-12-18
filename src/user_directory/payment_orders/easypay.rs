use super::provider_binding::accepts_cny_payment;
use super::{Error, Result, Store, opening::Opening};
use crate::user_directory::provider_directory::managed::Input;
use axum::http::StatusCode;
use md5::{Digest, Md5};
use reqwest::Url;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};
mod notification;
pub(in crate::user_directory) use notification::receive;

fn signature<'a>(sorted_fields: impl Iterator<Item = (&'a str, &'a str)>, key: &str) -> String {
    let mut digest = Md5::new();
    let mut first = true;
    for (name, value) in sorted_fields {
        if value.is_empty() || matches!(name, "sign" | "sign_type") {
            continue;
        }
        if !first {
            digest.update(b"&");
        }
        first = false;
        digest.update(name);
        digest.update(b"=");
        digest.update(value);
    }
    digest.update(key);
    hex::encode(digest.finalize())
}

fn gateway_error() -> Error {
    Error::OrderCreate(
        StatusCode::SERVICE_UNAVAILABLE,
        "PAYMENT_GATEWAY_ERROR",
        "payment gateway error: EasyPay order creation failed",
    )
}

fn endpoint(raw: &str, file: &str) -> Result<Url> {
    let mut url = Url::parse(raw.trim()).map_err(|_| gateway_error())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(gateway_error());
    }
    url.set_query(None);
    url.set_fragment(None);
    let path = url.path().trim_end_matches('/');
    let base = ["/submit.php", "/mapi.php", "/api.php"]
        .into_iter()
        .find(|suffix| path.to_ascii_lowercase().ends_with(suffix))
        .map_or(path, |suffix| &path[..path.len() - suffix.len()]);
    url.set_path(&format!("{base}/{file}"));
    Ok(url)
}

pub(super) struct Payment {
    url: Url,
    form: String,
    mobile: bool,
    popup: bool,
}

struct Inquiry {
    paid: bool,
    unpaid: bool,
    amount: Option<i128>,
    trade: String,
}

fn parse_inquiry(body: &Value, external: &str) -> Option<Inquiry> {
    let field = |name: &str| {
        if body[name].is_null() {
            &body["data"][name]
        } else {
            &body[name]
        }
    };
    let scalar = |v: &Value| match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().to_owned(),
        _ => String::new(),
    };
    if !body.is_object() {
        return None;
    }
    let code = &body["code"];
    if !code.is_null()
        && match code {
            Value::Number(n) => crate::groups::point_units(n.as_str(), 0).ok() != Some(1),
            Value::String(s) => s.trim().parse::<i64>().ok() != Some(1),
            _ => true,
        }
    {
        return None;
    }
    let echoed = scalar(field("out_trade_no"));
    if !echoed.is_empty() && echoed != external {
        return None;
    }
    let paid = match field("trade_status") {
        Value::String(s) => s == "TRADE_SUCCESS",
        Value::Null => scalar(field("status")) == "1",
        _ => return None,
    };
    Some(Inquiry {
        paid,
        unpaid: echoed == external
            && match field("trade_status") {
                Value::String(s) => matches!(s.as_str(), "WAIT_BUYER_PAY" | "TRADE_CLOSED"),
                Value::Null => scalar(field("status")) == "0",
                _ => false,
            },
        amount: crate::groups::point_units(&scalar(field("money")), 8)
            .ok()
            .filter(|v| *v > 0),
        trade: scalar(field("trade_no")),
    })
}

async fn inquire(config: &Input, external: &str) -> std::result::Result<Option<Inquiry>, ()> {
    let mut url = endpoint(config.field("apiBase"), "api.php").map_err(|_| ())?;
    let params = [
        ("act", "order"),
        ("pid", config.field("pid")),
        ("key", config.field("pkey")),
        ("out_trade_no", external),
    ];
    url.query_pairs_mut().extend_pairs(params);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ())?;
    let mut response = client
        .post(url)
        .form(&params)
        .send()
        .await
        .map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(parse_inquiry(
        &serde_json::from_slice(&bytes).map_err(|_| ())?,
        external,
    ))
}

struct Binding<'a> {
    instance: String,
    merchant: Option<&'a str>,
}

impl<'a> Binding<'a> {
    fn from_instance(doc: &'a Value, provider: &str, instance: String) -> Option<Self> {
        if provider != "easypay" {
            return None;
        }
        let merchant = doc["__archive_v1"]["provider_snapshot"]["merchant_id"]
            .as_str()
            .map(str::trim)
            .filter(|id| !id.is_empty());
        if !super::provider_binding::imported_order(doc) && merchant.is_none() {
            return None;
        }
        Some(Self { instance, merchant })
    }

    async fn resolve(
        store: &Store,
        db: &mut sqlx::SqliteConnection,
        doc: &'a Value,
    ) -> Result<Option<Self>> {
        Ok(super::provider_binding::resolve(store, db, doc)
            .await?
            .and_then(|(provider, id)| Self::from_instance(doc, &provider, id)))
    }

    fn matches_merchant(&self, pid: &str) -> bool {
        !pid.trim().is_empty()
            && self
                .merchant
                .is_none_or(|m| m.eq_ignore_ascii_case(pid.trim()))
    }
}

pub(super) async fn check_paid(
    store: &Store,
    doc: &Value,
    instance: &str,
    subscription_zone: Option<chrono_tz::Tz>,
) -> Result<super::reconcile::Check> {
    use super::reconcile::Check;
    if !accepts_cny_payment(doc) {
        return Ok(Check::Unconfirmed);
    }
    let Some(external) = doc["out_trade_no"].as_str().filter(|v| !v.is_empty()) else {
        return Ok(Check::Unconfirmed);
    };
    let mut tx = store.0.begin().await?;
    let Some(binding) = Binding::from_instance(doc, "easypay", instance.to_owned()) else {
        return Ok(Check::Unconfirmed);
    };
    let config = crate::user_directory::provider_directory::managed::easypay_query_config(
        store,
        &mut tx,
        &binding.instance,
    )
    .await;
    let config = match config {
        Err(Error::PaymentConfigUnproven)
            if doc["provider_key"].as_str().unwrap_or("").is_empty() =>
        {
            None
        }
        result => result?,
    };
    tx.commit().await?;
    let Some(config) = config else {
        return Ok(Check::Unconfirmed);
    };
    if !binding.matches_merchant(config.field("pid")) {
        return Ok(Check::Unconfirmed);
    }
    let mut result = match inquire(&config, external).await {
        Ok(Some(result)) => result,
        Ok(None) => return Ok(Check::Unconfirmed),
        Err(()) => return Ok(Check::QueryFailed("easypay", binding.instance)),
    };
    if result.paid && result.amount.is_none() {
        let Ok(Some(retry)) = inquire(&config, external).await else {
            return Ok(Check::PaidMismatch);
        };
        if !retry.paid {
            return Ok(Check::PaidMismatch);
        }
        result = retry;
    }
    if result.unpaid
        && doc["payment_trade_no"].as_str().is_none_or(|previous| {
            previous.is_empty() || previous == external || previous == result.trade
        })
    {
        return Ok(Check::Unpaid("easypay", binding.instance));
    }
    if !result.paid {
        return Ok(Check::Unconfirmed);
    };
    let Some(amount) = result.amount else {
        return Ok(Check::PaidMismatch);
    };
    let expected = crate::groups::point_units(
        doc["pay_amount"].as_number().ok_or(Error::Data)?.as_str(),
        8,
    )
    .map_err(|_| Error::Data)?;
    if amount.abs_diff(expected) > 1_000_000 {
        return Ok(Check::PaidMismatch);
    }

    let trade = if result.trade.is_empty() || result.trade.eq_ignore_ascii_case(external) {
        doc["payment_trade_no"].as_str().unwrap_or("")
    } else {
        &result.trade
    };
    if !trade.is_empty() && !super::provider_binding::matches_trade(doc, trade) {
        return Ok(Check::PaidMismatch);
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if Binding::resolve(store, &mut tx, doc)
        .await?
        .is_none_or(|current| {
            current.instance != binding.instance || !current.matches_merchant(config.field("pid"))
        })
    {
        return Ok(Check::Unconfirmed);
    }
    let changed = store
        .mark_provider_paid(
            &mut tx,
            doc,
            crate::groups::point_number(amount, 8),
            trade,
            "easypay",
        )
        .await?;
    tx.commit().await?;
    if changed {
        let id = doc["id"].as_str().ok_or(Error::Data)?;
        super::fulfillment::confirmed_payment(store, id, subscription_zone).await?;
    }
    Ok(Check::Paid)
}

impl Payment {
    pub(super) fn prepare(
        config: &Input,
        opening: &mut Opening,
        cfg: &Value,
        mode: &str,
        mobile: bool,
        token: Option<&str>,
    ) -> Result<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Method {
            r#type: String,
            upstream_type: String,
        }
        let method = opening.doc["payment_type"].as_str().ok_or(Error::Data)?;
        let mappings: Vec<Method> =
            serde_json::from_str(config.field("customMethods")).unwrap_or_default();
        let kind = mappings
            .iter()
            .find(|m| m.r#type.trim() == method)
            .map_or(method, |m| m.upstream_type.trim());
        let return_url = opening.gateway_return_url(config.field("returnUrl"), token)?;
        let subject = opening.subject(cfg, "CNY")?;
        let money =
            super::create::cents_text(opening.doc["pay_amount"].as_number().ok_or(Error::Data)?)?;
        let mut fields = BTreeMap::from([
            ("pid", config.field("pid")),
            ("type", kind),
            ("out_trade_no", &opening.trade),
            ("notify_url", config.field("notifyUrl")),
            ("return_url", &return_url),
            ("name", &subject),
            ("money", &money),
        ]);
        let cid = config.field(if kind.starts_with("alipay") {
            "cidAlipay"
        } else {
            "cidWxpay"
        });
        let cid = if cid.is_empty() {
            config.field("cid")
        } else {
            cid
        };
        if !cid.is_empty() {
            fields.insert("cid", cid);
        }
        if mobile {
            fields.insert("device", "mobile");
        }
        if mode != "popup" {
            fields.insert("clientip", opening.doc["client_ip"].as_str().unwrap_or(""));
        }
        let signature = signature(fields.iter().map(|(&k, &v)| (k, v)), config.field("pkey"));
        fields.insert("sign", &signature);
        fields.insert("sign_type", "MD5");
        let form = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields)
            .finish();
        opening.doc["__archive_v1"]["provider_snapshot"]["merchant_id"] =
            config.field("pid").trim().into();
        Ok(Self {
            url: endpoint(
                config.field("apiBase"),
                if mode == "popup" {
                    "submit.php"
                } else {
                    "mapi.php"
                },
            )?,
            form,
            mobile,
            popup: mode == "popup",
        })
    }

    pub(super) async fn details(mut self) -> Result<(String, String, String)> {
        if self.popup {
            self.url.set_query(Some(&self.form));
            return Ok((String::new(), self.url.to_string(), String::new()));
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| gateway_error())?;
        let mut response = client
            .post(self.url.clone())
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(self.form)
            .send()
            .await
            .map_err(|_| gateway_error())?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| gateway_error())? {
            if bytes.len() + chunk.len() > 1024 * 1024 {
                return Err(gateway_error());
            }
            bytes.extend_from_slice(&chunk);
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Reply {
            code: i32,
            trade_no: String,
            payurl: String,
            payurl2: String,
            qrcode: String,
        }
        let reply: Reply = serde_json::from_slice(&bytes).map_err(|_| gateway_error())?;
        if reply.code != 1 {
            return Err(gateway_error());
        }
        let resolve = |raw: String| {
            let clean = raw.replace('\0', "");
            if clean.trim().starts_with('/')
                && let Ok(url) = self.url.join(clean.trim())
            {
                return url.to_string();
            }
            clean
        };
        Ok((
            reply.trade_no.replace('\0', ""),
            resolve(if self.mobile && !reply.payurl2.is_empty() {
                reply.payurl2
            } else {
                reply.payurl
            }),
            resolve(reply.qrcode),
        ))
    }
}

#[cfg(test)]
mod binding_tests {
    use super::*;
    use serde_json::json;

    use super::super::provider_binding::unique_legacy_instance;

    #[test]
    fn legacy_resolution_counts_disabled_and_cross_provider_candidates() {
        let rows = [
            json!({"id":"one","provider_key":"easypay","enabled":false,"supported_types":["alipay_direct"]}),
            json!({"id":"two","provider_key":"alipay","enabled":true}),
            json!({"id":"three","provider_key":"stripe","enabled":true}),
        ];
        assert_eq!(
            unique_legacy_instance(&rows, "easypay", "alipay_direct"),
            Some(&rows[0])
        );
        assert_eq!(unique_legacy_instance(&rows, "", "alipay"), None);
        assert_eq!(
            unique_legacy_instance(&rows[..1], "", "alipay_direct"),
            Some(&rows[0])
        );
        assert_eq!(unique_legacy_instance(&rows, "easypay", "card"), None);
        assert_eq!(unique_legacy_instance(&rows, "", ""), None);
    }

    #[test]
    fn subscription_currency_uses_source_evidence_across_import_versions() {
        let mut doc = json!({"order_type":"subscription","wallet_only":false,"pay_amount":3,
            "currency":"","__archive_v1":{"source":"fixture","provider_snapshot":{}}});
        for (source, snapshot, expected) in [
            (None, None, false),
            (None, Some("CNY"), true),
            (None, Some(""), false),
            (Some(""), None, true),
            (Some("cny"), Some("CNY"), true),
            (Some("USD"), Some("CNY"), false),
            (Some("CNY"), Some("USD"), false),
        ] {
            doc["__archive_v1"]["source_currency"] = json!(source);
            doc["__archive_v1"]["provider_snapshot"]["currency"] = json!(snapshot);
            assert_eq!(accepts_cny_payment(&doc), expected);
        }
        doc["__archive_v1"]["source_currency"] = "CNY".into();
        doc["__archive_v1"]["provider_snapshot"]["currency"] = "CNY".into();
        doc["pay_amount"] = 0.into();
        assert!(!accepts_cny_payment(&doc));
        doc["pay_amount"] = 3.into();
        doc["wallet_only"] = true.into();
        assert!(!accepts_cny_payment(&doc));
    }

    #[test]
    fn merchant_matches_the_original_instance_snapshot() {
        let mut doc = json!({"order_type":"balance","__archive_v1":{"source":"legacy","provider_snapshot":{}}});
        assert!(Binding::from_instance(&doc, "stripe", "test".into()).is_none());
        let binding = Binding::from_instance(&doc, "easypay", "test".into()).unwrap();
        assert!(binding.matches_merchant("merchant"));
        assert!(!binding.matches_merchant(""));
        doc["__archive_v1"]["provider_snapshot"]["merchant_id"] = "Original".into();
        let binding = Binding::from_instance(&doc, "easypay", "test".into()).unwrap();
        assert!(binding.matches_merchant("original"));
        assert!(!binding.matches_merchant("changed"));
    }
}
