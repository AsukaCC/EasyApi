use anyhow::{Context, Result, ensure};
use reqwest::{Client, Request};
use serde::Deserialize;
use std::time::Duration;
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

pub struct StripeRefund<'a> {
    pub payment_intent: &'a str,
    /// Persist this identity with the refund before calling Stripe.
    pub request_id: &'a str,
    pub amount: &'a str,
    pub currency: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RefundStatus {
    Succeeded,
    Failed,
    Pending,
}

pub struct RefundReceipt {
    pub id: String,
    pub status: RefundStatus,
}

fn status(raw: &str) -> RefundStatus {
    match raw {
        "succeeded" => RefundStatus::Succeeded,
        "failed" | "canceled" => RefundStatus::Failed,
        _ => RefundStatus::Pending,
    }
}

fn minor_units(amount: &str, currency: &str) -> Result<i64> {
    let code = currency.trim().to_ascii_uppercase();
    ensure!(
        code.is_empty() || code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()),
        "invalid refund currency"
    );
    let (scale, multiplier) = refund_currency_unit(&code);
    let units = crate::groups::point_units(amount.trim(), scale)
        .ok()
        .and_then(|n| n.checked_mul(multiplier))
        .and_then(|n| i64::try_from(n).ok())
        .filter(|n| *n > 0)
        .context("invalid refund amount")?;
    Ok(units)
}

pub(crate) fn refund_currency_unit(code: &str) -> (u32, i128) {
    match code {
        "BIF" | "CLP" | "DJF" | "GNF" | "JPY" | "KMF" | "KRW" | "MGA" | "PYG" | "RWF" | "VND"
        | "VUV" | "XAF" | "XOF" | "XPF" => (0, 1),
        "ISK" | "UGX" => (0, 100),
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => (3, 1),
        _ => (2, 1),
    }
}

impl StripeRefund<'_> {
    fn request(&self, client: &Client, secret: &str, refund_id: Option<&str>) -> Result<Request> {
        let endpoint = "https://api.stripe.com/v1/refunds";
        let request = if let Some(id) = refund_id.map(str::trim).filter(|s| !s.is_empty()) {
            ensure!(
                id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                "invalid Stripe refund ID"
            );
            client.get(format!("{endpoint}/{id}"))
        } else {
            let request_id = self.request_id.trim();
            ensure!(
                !request_id.is_empty() && !self.payment_intent.trim().is_empty(),
                "missing Stripe refund identity"
            );
            let minor = minor_units(self.amount, self.currency)?;
            let body = form_urlencoded::Serializer::new(String::new())
                .append_pair("payment_intent", self.payment_intent)
                .append_pair("amount", &minor.to_string())
                .append_pair("reason", "requested_by_customer")
                .finish();
            client
                .post(endpoint)
                .header("Idempotency-Key", format!("re-{request_id}"))
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(body)
        };
        request
            .bearer_auth(secret)
            .build()
            .map_err(|_| anyhow::anyhow!("invalid Stripe refund request"))
    }

    /// With a known receipt ID retrieve it, otherwise replay the original submission.
    /// An error leaves the payment outcome unknown.
    pub async fn submit_or_query(
        &self,
        secret: &str,
        refund_id: Option<&str>,
    ) -> Result<RefundReceipt> {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()?;
        let request = self.request(&client, secret, refund_id)?;
        let mut response = client
            .execute(request)
            .await
            .map_err(|_| anyhow::anyhow!("Stripe refund transport error"))?;
        ensure!(
            response.status().is_success(),
            "Stripe refund response unavailable"
        );
        let mut bytes = Zeroizing::new(Vec::new());
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| anyhow::anyhow!("incomplete Stripe refund response"))?
        {
            ensure!(
                bytes.len() + chunk.len() <= 256 * 1024,
                "Stripe refund response too large"
            );
            bytes.extend_from_slice(&chunk);
        }
        #[derive(Deserialize)]
        struct Receipt {
            id: String,
            status: String,
            payment_intent: String,
            amount: i64,
            currency: String,
        }
        let receipt: Receipt = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("invalid Stripe refund response"))?;
        let currency = self.currency.trim();
        let currency = if currency.is_empty() { "CNY" } else { currency };
        ensure!(
            receipt.id.starts_with("re_")
                && refund_id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .is_none_or(|s| s == receipt.id)
                && receipt.payment_intent == self.payment_intent
                && receipt.amount == minor_units(self.amount, currency)?
                && receipt.currency.eq_ignore_ascii_case(currency),
            "Stripe refund receipt mismatch"
        );
        Ok(RefundReceipt {
            id: receipt.id,
            status: status(&receipt.status),
        })
    }
}
