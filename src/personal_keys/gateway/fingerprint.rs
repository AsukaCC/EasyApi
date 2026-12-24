//! The system test principal meters upstream usage without a personal key or wallet.
use super::{Tariff, TextTokens};
use crate::{
    Store,
    system_tests::{Meter, Outcome, Purpose, Request, Ticket, Usage},
};
use sqlx::{Sqlite, Transaction};

#[derive(Clone)]
pub(crate) enum NativeModel {
    Anthropic(String),
    Bedrock(String),
    Vertex(String),
    Codex(String),
}

impl NativeModel {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Anthropic(id) | Self::Bedrock(id) | Self::Vertex(id) | Self::Codex(id) => id,
        }
    }
}

pub(crate) struct Sample {
    pub account: String,
    pub group: Option<String>,
    pub stream: bool,
    pub model: String,
    pub effort: String,
    pub request_id: String,
    pub endpoint: Option<&'static str>,
    pub native_model: Option<NativeModel>,
    pub meter_account: bool,
}

pub(crate) struct Receipt {
    ticket: Ticket,
    tariff: Option<Tariff>,
    meter_account: bool,
}

fn text_tariff(model: &str) -> Option<Tariff> {
    let target = crate::accounts::model_names::codex_model(model);
    Tariff::responses_price_id(target)
        .and_then(Tariff::responses)
        .map(|t| {
            t.with_long_context(true).at_request_time(
                chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp(),
                None,
            )
        })
}

impl Sample {
    pub(crate) async fn admit(&self, mut tx: Transaction<'static, Sqlite>) -> Option<Receipt> {
        let native = self.native_model.as_ref().map(NativeModel::id);
        let tariff = text_tariff(native.unwrap_or(&self.model));
        // A custom deployment may serve a model without a published tariff.
        // Never bypass a configured upstream spending limit in that case.
        if self.meter_account && tariff.is_none() {
            return None;
        }
        let mut request = Request::new(Purpose::Fingerprint);
        request.request_id = Some(&self.request_id);
        request.account = Some(&self.account);
        request.group = self.group.as_deref();
        request.model = Some(&self.model);
        request.upstream_model = native;
        request.effort = (!self.effort.is_empty()).then_some(self.effort.as_str());
        request.upstream_path = Some(self.endpoint.unwrap_or("/v1/responses"));
        request.stream = self.stream;
        let ticket = request.start_on(&mut tx).await.ok()?;
        tx.commit().await.ok()?;
        Some(Receipt {
            ticket,
            tariff,
            meter_account: self.meter_account,
        })
    }
}

impl Receipt {
    pub(crate) fn connection(
        ticket: Ticket,
        text_model: Option<&str>,
        meter_account: bool,
    ) -> Self {
        Self {
            ticket,
            tariff: text_model.and_then(text_tariff),
            meter_account,
        }
    }

    pub(crate) async fn record(
        self,
        store: &Store,
        meter: Meter,
        duration: std::time::Duration,
        first_ms: Option<i64>,
        outcome: Outcome,
    ) -> bool {
        let tokens = TextTokens {
            input: meter.input,
            output: meter.output,
            cached: u64::from(meter.read),
            writes: super::CacheWrites {
                total: meter.write,
                ..Default::default()
            },
            ..Default::default()
        };
        let invalid = || async {
            // A malformed meter is a completed failed test, not a pending job.
            let _ = self
                .ticket
                .record(store, Outcome::Failed, duration, Usage::default())
                .await;
            false
        };
        if meter.input > i64::MAX as u64 || meter.output > i64::MAX as u64 {
            return invalid().await;
        }
        let base = match self.tariff {
            Some(tariff) => {
                if !tariff
                    .limits()
                    .is_some_and(|limits| limits.contains(tokens.full_input(), tokens.output))
                {
                    return invalid().await;
                }
                let Ok((amount, _)) = tokens.cost(tariff, 0, None, false) else {
                    return invalid().await;
                };
                amount
            }
            None => Default::default(),
        };
        self.ticket
            .record(
                store,
                outcome,
                duration,
                Usage {
                    input: meter.input,
                    output: meter.output,
                    read: meter.read,
                    write: meter.write,
                    first_ms,
                    response_model: meter.model,
                    base,
                    meter_account: self.meter_account,
                },
            )
            .await
            .is_ok()
    }
}
