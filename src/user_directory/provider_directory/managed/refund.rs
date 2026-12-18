use super::{Error, Input, wxpay};
use serde_json::Value;

type Failure = (&'static str, String);

impl Input {
    pub(in crate::user_directory) fn refund_currency(&self) -> String {
        match self.field("currency").trim() {
            "" => "CNY".into(),
            value => value.to_ascii_uppercase(),
        }
    }

    pub(super) fn airwallex_config_error(&self) -> Option<String> {
        for key in ["clientId", "apiKey", "webhookSecret", "apiBase"] {
            if self.field(key).trim().is_empty() {
                return Some(format!("airwallex config missing required key: {key}"));
            }
        }
        let base = self
            .field("apiBase")
            .trim()
            .split(['?', '#'])
            .next()
            .unwrap_or("");
        let Ok(uri) = base.parse::<axum::http::Uri>() else {
            return Some("airwallex apiBase must be an HTTPS URL".into());
        };
        let Some(authority) = uri
            .authority()
            .filter(|_| uri.scheme_str() == Some("https"))
        else {
            return Some("airwallex apiBase must be an HTTPS URL".into());
        };
        if !["api-demo.airwallex.com", "api.airwallex.com"]
            .iter()
            .any(|host| authority.as_str().eq_ignore_ascii_case(host))
        {
            return Some(
                "airwallex apiBase host must be api-demo.airwallex.com or api.airwallex.com".into(),
            );
        }
        if !matches!(uri.path().trim_end_matches('/'), "" | "/api/v1") {
            return Some("airwallex apiBase path must be /api/v1".into());
        }
        for (key, len, message) in [
            (
                "currency",
                3,
                "airwallex config currency: payment currency must be a 3-letter ISO currency code",
            ),
            (
                "countryCode",
                2,
                "airwallex config countryCode must be a two-letter ISO country code",
            ),
        ] {
            let value = self.field(key).trim();
            if !value.is_empty()
                && (value.len() != len || !value.bytes().all(|ch| ch.is_ascii_alphabetic()))
            {
                return Some(message.into());
            }
        }
        None
    }

    // Only authoritative instance configuration can prove a pre-submission
    // failure. A redacted catalog entry must never release a wallet hold.
    pub(in crate::user_directory) fn official_refund_failure(
        &self,
        snapshot: &Value,
    ) -> Option<Failure> {
        let unavailable = |message: String| {
            (
                "PROVIDER_UNAVAILABLE",
                format!("create provider from instance: {message}"),
            )
        };
        let mismatch = |field: &str, label: &str, actual: &str| {
            let expected = snapshot[field].as_str()?.trim();
            if expected.is_empty() || expected.eq_ignore_ascii_case(actual) {
                return None;
            }
            let detail = if actual.is_empty() {
                format!("{} {label} missing", self.provider_key)
            } else {
                format!(
                    "{} {label} mismatch: expected {expected}, got {actual}",
                    self.provider_key
                )
            };
            Some(("PROVIDER_METADATA_MISMATCH", detail))
        };
        match self.provider_key.as_str() {
            "alipay" => {
                for key in ["appId", "privateKey"] {
                    if self.field(key).is_empty() {
                        return Some(unavailable(format!(
                            "alipay config missing required key: {key}"
                        )));
                    }
                }
                let app = self.field("appId").trim();
                if app.is_empty() {
                    return None;
                }
                mismatch("merchant_app_id", "app_id", app)
            }
            "airwallex" => {
                if let Some(error) = self.airwallex_config_error() {
                    return Some(unavailable(error));
                }
                mismatch("merchant_id", "account_id", self.field("accountId").trim())
                    .or_else(|| mismatch("currency", "currency", &self.refund_currency()))
            }
            "stripe" => {
                if self.field("secretKey").is_empty() {
                    return Some(unavailable(
                        "stripe config missing required key: secretKey".into(),
                    ));
                }
                let currency = self.refund_currency();
                if currency.len() != 3 || !currency.bytes().all(|ch| ch.is_ascii_alphabetic()) {
                    return Some(unavailable("stripe config currency: payment currency must be a 3-letter ISO currency code".into()));
                }
                mismatch("currency", "currency", &currency)
            }
            // The pinned WeChat provider has no MerchantIdentityMetadata.
            // Historical binding is checked separately before dispatch.
            "wxpay" => match wxpay::validate(self) {
                Err(Error::PaymentChannel(_, reason, message, metadata)) => {
                    let mut fields: Vec<_> = metadata
                        .as_object()?
                        .iter()
                        .filter_map(|(key, value)| Some(format!("{key}:{}", value.as_str()?)))
                        .collect();
                    fields.sort();
                    Some(unavailable(format!(
                        "error: code=400 reason={reason:?} message={message:?} metadata=map[{}]",
                        fields.join(" ")
                    )))
                }
                _ => None,
            },
            _ => None,
        }
    }
}
