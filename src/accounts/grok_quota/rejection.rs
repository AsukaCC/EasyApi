//! Scheduling effects of a definitive Grok HTTP rejection. Keep response bodies out of storage.
use super::{Failure, Report, failure};
use crate::accounts::{
    Result,
    openai_ws::Account,
    temp_rules::{self, Change},
};
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub(crate) enum Class {
    Content,
    Free(Option<String>),
    Spending,
    Payment,
    Empty,
    Capacity(Option<String>),
    Status,
}

impl Class {
    fn from_body(status: u16, low: &str, model: &str) -> Self {
        if status == 403 && failure::content_rejection(low) {
            return Self::Content;
        }
        if failure::free_usage(low) {
            let model = failure_model(low, model);
            let scoped = low.contains("for model")
                || low.contains("模型")
                || low.contains("free usage") && low.contains(&model);
            return Self::Free(scoped.then_some(model));
        }
        if failure::billing_quota(low) || status == 402 {
            return if low.contains("spending") || low.contains("credits") {
                Self::Spending
            } else {
                Self::Payment
            };
        }
        if [
            "empty model output",
            "no content/tool_calls",
            "no client-visible content",
            "empty_upstream",
            "empty-model-output",
            "empty_model_output",
            "empty upstream",
        ]
        .iter()
        .any(|s| low.contains(s))
        {
            return Self::Empty;
        }
        if [
            "capacity",
            "overloaded",
            "server_busy",
            "too many concurrent",
            "engine_overloaded",
        ]
        .iter()
        .any(|s| low.contains(s))
        {
            let model = failure_model(low, model);
            return Self::Capacity(model.contains("multi-agent").then_some(model));
        }
        Self::Status
    }

    pub(crate) fn switch(&self, status: u16) -> bool {
        match self {
            Self::Content => false,
            Self::Status => matches!(status, 401 | 402 | 403 | 405 | 429 | 500..=599),
            _ => true,
        }
    }

    pub(super) fn apply_spending(&self, report: &mut Report) {
        if *self == Self::Spending {
            report.failure = Failure::Spending;
        }
    }

    pub(super) fn cooldown(
        &self,
        account: &Account,
        status: u16,
        low: &str,
        now: i64,
        key: &str,
        rate: Option<i64>,
    ) -> Result<Option<Change>> {
        // The fixed upstream checks explicit 403 rules for pooled accounts and for
        // ordinary entitlement failures that have no earlier body-specific decision.
        if status == 403
            && (account.pool.is_some() || *self == Self::Status)
            && let Some(rule) = temp_rules::matched(
                &account.rules,
                &account.model,
                status,
                low,
                now,
                false,
                |s| account.echoes_credential(s) || !key.is_empty() && s.contains(key),
            )?
        {
            return Ok(Some(rule));
        }
        if account.pool.is_some() {
            return Ok(None);
        }
        let (secs, reason, model) = match self {
            Self::Free(Some(model)) => {
                return Ok(Some(Change::Model {
                    model: model.clone(),
                    until: rate.unwrap_or(now + 600),
                    reason: "grok free usage exhausted".into(),
                }));
            }
            Self::Free(None) if rate.is_none() => (600, "grok free usage exhausted", None),
            Self::Payment => (1800, "grok payment required", None),
            Self::Empty => (240, "grok empty model output", None),
            Self::Capacity(model) => (180, "grok model capacity", model.as_ref()),
            Self::Status => match status {
                401 => (600, "grok credentials unauthorized", None),
                403 => (1800, "grok access or entitlement denied", None),
                500..=599 => (120, "grok upstream temporary error", None),
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        let until = now + secs;
        Ok(Some(match model {
            Some(model) => Change::Model {
                model: model.clone(),
                until,
                reason: reason.into(),
            },
            None => Change::Account {
                until,
                reason: reason.into(),
            },
        }))
    }
}

fn failure_model(body: &str, selected: &str) -> String {
    use std::sync::LazyLock;
    static NAMED: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?:for\s+model|model|模型)\s*[:：]?\s*([a-z0-9][a-z0-9._-]{2,80})")
            .unwrap()
    });
    let json = serde_json::from_str::<Value>(body).ok();
    let structured = json.as_ref().and_then(|v| {
        [v["error"]["model"].as_str(), v["model"].as_str()]
            .into_iter()
            .flatten()
            .find(|name| super::known_text_model(name))
    });
    let name = structured.or_else(|| {
        NAMED
            .captures_iter(body)
            .filter_map(|c| c.get(1))
            .map(|m| m.as_str().trim_end_matches('.'))
            .find(|m| super::known_text_model(m))
    });
    name.map(super::mapped_text_model)
        .unwrap_or(selected)
        .to_owned()
}

pub(crate) struct Rejection {
    pub class: Class,
    pub cooled: bool,
}

pub(crate) async fn observe(
    store: &crate::Store,
    account: &Account,
    headers: &axum::http::HeaderMap,
    status: u16,
    body: &[u8],
    key: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Rejection {
    let low = String::from_utf8_lossy(body).to_lowercase();
    let class = Class::from_body(status, &low, &account.model);
    let cooled = if class == Class::Content {
        false
    } else {
        super::passive::persist(
            store,
            account,
            headers,
            status,
            key,
            now,
            Some((&class, &low)),
        )
        .await
        .unwrap_or_else(|_| {
            store.log_warning("gateway.grok", "Grok rejection state could not be saved");
            false
        })
    };
    Rejection { class, cooled }
}
