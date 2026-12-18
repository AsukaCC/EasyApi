use crate::accounts::grok_quota::snapshot::{BillingProductSummary, BillingSummary};
use bigdecimal::{BigDecimal, ToPrimitive, Zero};
use serde::Deserialize;
use serde_json::{Number, Value};
use std::str::FromStr;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Config {
    current_period: Option<Period>,
    credit_usage_percent: Option<f64>,
    product_usage: Option<Vec<Option<Product>>>,
    monthly_limit: Value,
    used: Value,
    prepaid_balance: Value,
    on_demand_cap: Value,
    on_demand_used: Value,
    billing_period_start: Option<String>,
    billing_period_end: Option<String>,
    top_up_method: Option<String>,
    is_unified_billing_user: Option<bool>,
}
#[derive(Default, Deserialize)]
struct Period {
    #[serde(rename = "type")]
    kind: Option<String>,
    start: Option<String>,
    end: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    product: Option<String>,
    usage_percent: Option<f64>,
}

fn trimmed(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn amount(value: &Value) -> Option<BigDecimal> {
    let v = value.get("val").unwrap_or(value);
    let s = match v {
        Value::String(s) => s.trim(),
        Value::Number(n) => n.as_str(),
        _ => return None,
    };
    // Bound both precision and exponent before decimal arithmetic or rendering.
    if s.len() > 128
        || s.split_once(['e', 'E']).is_some_and(|(_, raw)| {
            raw.parse::<i32>()
                .ok()
                .is_none_or(|e| e.unsigned_abs() > 308)
        })
    {
        return None;
    }
    let d = BigDecimal::from_str(s).ok()?;
    (d.fractional_digit_count().unsigned_abs() <= 308 && d.to_f64()?.is_finite()).then_some(d)
}

fn number(amount: &BigDecimal) -> Option<Number> {
    amount.normalized().to_string().parse().ok()
}

impl Config {
    pub(super) fn summary(self) -> Option<BillingSummary> {
        let period = self.current_period.unwrap_or_default();
        let period_type = period.kind.unwrap_or_default().to_ascii_lowercase();
        let products: Vec<_> = self
            .product_usage
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|p| {
                Some(Some(BillingProductSummary {
                    product: Some(trimmed(p.product)?),
                    usage_percent: p.usage_percent,
                }))
            })
            .collect();
        let limit = amount(&self.monthly_limit);
        let used = amount(&self.used);
        let prepaid = amount(&self.prepaid_balance);
        let cap = amount(&self.on_demand_cap);
        let demand_used = amount(&self.on_demand_used);
        let billing_start = trimmed(self.billing_period_start);
        let billing_end = trimmed(self.billing_period_end);
        let weekly = self.credit_usage_percent.is_some()
            || period_type.contains("weekly")
            || !products.is_empty()
            || prepaid.is_some()
            || cap.is_some()
            || demand_used.is_some();
        let monthly = limit.is_some() || used.is_some() || (!weekly && billing_end.is_some());
        if !weekly && !monthly {
            return None;
        }
        let positive_limit = limit.as_ref().filter(|n| **n > BigDecimal::zero());
        let included = used
            .as_ref()
            .map(|n| positive_limit.map_or(n, |limit| limit.min(n)));
        let used_percent = included
            .zip(positive_limit)
            .and_then(|(used, limit)| ((used * 100u32) / limit).to_f64())
            .filter(|n| n.is_finite());
        let dollars = |n: &BigDecimal| number(&(n * BigDecimal::new(1.into(), 2)));
        let plan = match limit.as_ref().and_then(|d| d.round(0).to_i64()) {
            Some(15_000) => Some("SuperGrok".into()),
            Some(150_000) => Some("SuperGrok Heavy".into()),
            _ => None,
        };
        Some(BillingSummary {
            period_type: Some(
                if weekly && (!period_type.contains("monthly") || period_type.contains("weekly")) {
                    "weekly"
                } else {
                    "monthly"
                }
                .into(),
            ),
            usage_percent: self.credit_usage_percent,
            period_start: if weekly {
                trimmed(period.start)
            } else {
                billing_start.clone()
            },
            period_end: if weekly {
                trimmed(period.end)
            } else {
                billing_end.clone()
            },
            product_usage: (!products.is_empty()).then_some(products),
            monthly_limit_cents: limit.as_ref().and_then(number),
            used_cents: used.as_ref().and_then(number),
            included_used_cents: included.and_then(number),
            used_percent,
            billing_period_start: billing_start.filter(|_| monthly),
            billing_period_end: billing_end.filter(|_| monthly),
            prepaid_balance: prepaid.as_ref().and_then(number),
            on_demand_cap: cap.as_ref().and_then(number),
            on_demand_used: demand_used.as_ref().and_then(number),
            monthly_limit: limit.as_ref().and_then(dollars),
            monthly_used: used.as_ref().and_then(dollars),
            top_up_method: trimmed(self.top_up_method),
            is_unified_billing_user: self.is_unified_billing_user.filter(|v| *v),
            plan,
            ..Default::default()
        })
    }
}

pub(super) fn merge(
    mut out: BillingSummary,
    weekly: Option<BillingSummary>,
    monthly: Option<BillingSummary>,
    codes: [u16; 2],
    now: &str,
) -> BillingSummary {
    let previous = out
        .updated_at
        .as_ref()
        .filter(|s| !s.is_empty())
        .or(out.fetched_at.as_ref());
    if out.weekly_updated_at.as_deref().unwrap_or("").is_empty()
        && (out.usage_percent.is_some()
            || out.product_usage.as_ref().is_some_and(|p| !p.is_empty()))
    {
        out.weekly_updated_at = previous.cloned();
    }
    if out.monthly_updated_at.as_deref().unwrap_or("").is_empty()
        && (out.monthly_limit_cents.is_some() || out.used_percent.is_some())
    {
        out.monthly_updated_at = previous.cloned();
    }
    let mut failed = Vec::new();
    let [ws, ms] = codes;
    let status = if weekly.is_some() && (200..300).contains(&ws) {
        ws
    } else if monthly.is_some() && (200..300).contains(&ms) {
        ms
    } else if weekly.is_none() && monthly.is_none() && codes.contains(&403) {
        403
    } else if ws != 0 {
        ws
    } else {
        ms
    };
    if let Some(w) = weekly {
        out.period_type = w.period_type;
        out.period_start = w.period_start;
        out.period_end = w.period_end;
        out.usage_percent = w.usage_percent;
        out.product_usage = w.product_usage;
        out.prepaid_balance = w.prepaid_balance.or(out.prepaid_balance);
        out.on_demand_cap = w.on_demand_cap.or(out.on_demand_cap);
        out.on_demand_used = w.on_demand_used.or(out.on_demand_used);
        out.top_up_method = w.top_up_method.or(out.top_up_method);
        out.is_unified_billing_user = w.is_unified_billing_user.or(out.is_unified_billing_user);
        out.weekly_updated_at = Some(now.into());
    } else {
        failed.push(Some("weekly".into()));
    }
    if let Some(m) = monthly {
        if out.period_type.as_deref().unwrap_or("").is_empty() {
            out.period_type = Some("monthly".into());
        }
        out.monthly_limit_cents = m.monthly_limit_cents;
        out.used_cents = m.used_cents;
        out.included_used_cents = m.included_used_cents;
        out.billing_period_start = m.billing_period_start;
        out.billing_period_end = m.billing_period_end;
        out.used_percent = m.used_percent;
        out.monthly_limit = m.monthly_limit;
        out.monthly_used = m.monthly_used;
        out.on_demand_cap = out.on_demand_cap.or(m.on_demand_cap);
        out.on_demand_used = out.on_demand_used.or(m.on_demand_used);
        out.plan = m.plan;
        out.monthly_updated_at = Some(now.into());
    } else {
        failed.push(Some("monthly".into()));
    }
    out.partial = (!failed.is_empty()).then_some(true);
    out.failed_windows = (!failed.is_empty()).then_some(failed);
    out.weekly_status_code = (ws != 0).then_some(ws.into());
    out.monthly_status_code = (ms != 0).then_some(ms.into());
    out.status_code = (status != 0).then_some(status.into());
    out.source = Some("billing_probe".into());
    out.updated_at = Some(now.into());
    out.fetched_at = Some(now.into());
    out
}
