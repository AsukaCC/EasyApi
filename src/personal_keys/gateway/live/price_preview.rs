//! Price expired source calls against creation-time tariffs and candidate balances.
//! Use the source sample clock for media duration and subscription eligibility.
mod dynamic;
mod postings;
use crate::{Store, groups::ModelPricing, model_channels, wallet::Amount};
use anyhow::{Context, Result, ensure};
use bigdecimal::BigDecimal;
use num_traits::ToPrimitive;
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use sqlx::{Connection, SqliteConnection};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Default, Serialize)]
pub struct Preview {
    receipt_or_uncertain: u64,
    candidate_usage_without_receipt: u64,
    media_unexpired: u64,
    missing_inputs: u64,
    group_quotes: u64,
    channel_quotes: u64,
    hydrated_quotes: u64,
    before_dynamic_discounts: Amount,
    billing_routes: BTreeMap<BillingRoute, RouteTotal>,
    account_usage: AccountUsage,
    candidate_customer_price: dynamic::Summary,
    normal_mode_postings: postings::Summary,
    simple_mode_postings: postings::SimpleSummary,
}

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum BillingRoute {
    Wallet,
    Subscription,
    InvalidSnapshot,
    SubscriptionUnavailable,
    SubscriptionOwnerMismatch,
    SubscriptionInactive,
    SubscriptionChargeUndetermined,
}

#[derive(Default, Serialize)]
struct RouteTotal {
    quotes: u64,
    before_dynamic_discounts: Amount,
}

#[derive(Default, Serialize)]
struct AccountUsage {
    custom_price_quotes: u64,
    total_cost_quotes: u64,
    missing_inputs: u64,
    amount: Amount,
}

struct AccountQuote {
    cost: Amount,
    custom_price: bool,
}

struct Quote {
    cost: Amount,
    per_request: bool,
    hydrated: bool,
    route: BillingRoute,
    account: Option<AccountQuote>,
    projected: Option<dynamic::Price>,
    postings: Option<postings::Charges>,
    simple_windows: Option<Amount>,
}

#[derive(sqlx::FromRow)]
struct Row {
    call_hash: Vec<u8>,
    key_id: String,
    source_account_id: String,
    receipt_state: String,
    request_tag: Vec<u8>,
    envelope: Vec<u8>,
    has_receipt: bool,
    has_usage: bool,
}

#[derive(Deserialize)]
struct Input<'a> {
    call_hash: &'a str,
    key_id: &'a str,
    source_account_id: &'a str,
    receipt_state: &'a str,
    user_id: &'a str,
    created_ms: Option<i64>,
    expires_ms: Option<i64>,
    sampled_ms: i64,
    plain_openai_account: Option<bool>,
    billing_model: Option<String>,
    model: Value,
    billing_snapshot: Value,
    hydrated_billing_snapshot: Option<Value>,
}

impl Input<'_> {
    fn price_snapshot(&self) -> Option<(Value, bool)> {
        match &self.billing_snapshot {
            Value::Null => (),
            Value::String(s) if s.trim().is_empty() => (),
            Value::String(s) => return Some((serde_json::from_str(s).ok()?, false)),
            _ => return None,
        }
        Some((self.hydrated_billing_snapshot.clone()?, true))
    }
}

fn number(n: &Number) -> Option<BigDecimal> {
    if n.as_str().len() > 128 {
        return None;
    }
    let d: BigDecimal = n.as_str().parse().ok()?;
    (d.fractional_digit_count().unsigned_abs() <= 128).then_some(d)
}

// A zero labeled or context rate falls back to the next tier. The default
// per-request rate may itself be zero. A missing audio price uses 0.05/min.
fn unit_price(rule: Option<&ModelPricing>, snapshot: &Value) -> Option<BigDecimal> {
    if let Some(rule) = rule {
        for tier in [
            rule.live_labeled_price(),
            rule.price_intervals()
                .find(|(min, max, _)| *min < 0 && max.is_none_or(|n| n >= 0))
                .and_then(|(_, _, units)| units.per_request_price.as_ref()),
        ]
        .into_iter()
        .flatten()
        {
            let price = number(tier)?;
            if price != 0 {
                return (price > 0).then_some(price);
            }
        }
        return match &rule.units.per_request_price {
            Some(n) => number(n).filter(|d| d >= &BigDecimal::from(0)),
            None => Some(BigDecimal::from(0)),
        };
    }
    match &snapshot["RealtimePricePerMin"] {
        Value::Null => Some(BigDecimal::new(5.into(), 2)),
        Value::Number(n) => Some(number(n)?.max(BigDecimal::from(0))),
        _ => None,
    }
}

// Scale before dividing. With nonnegative values, adding half the divisor
// and taking the integer quotient rounds once to the wallet's eight places.
fn metered_amount(
    unit: BigDecimal,
    rate: BigDecimal,
    ms: i64,
    per_request: bool,
) -> Option<Amount> {
    let ms = if per_request && ms == 0 { 60_000 } else { ms };
    let numerator = unit * rate.max(BigDecimal::from(0)) * BigDecimal::from(ms) * 100_000_000u32;
    let integer = (numerator + 30_000u32)
        .with_scale(0)
        .into_bigint_and_scale()
        .0;
    Amount::from_units((integer / 60_000u32).to_i128()?)
}

fn account_rate(snapshot: &Value) -> Option<BigDecimal> {
    match &snapshot["AccountRateMultiplier"] {
        Value::Null => Some(0.into()),
        Value::Number(n) => {
            let rate = number(n)?;
            Some(if rate < 0 { 1.into() } else { rate })
        }
        _ => None,
    }
}

// A Live result contains no token usage, images or upstream model. Account
// rules see the original call model and a request count of one. A positive
// custom price overrides the entire call, including multi-minute sessions.
fn account_quote(
    channel: Option<&model_channels::BillingChannel>,
    group: &str,
    input: &Input<'_>,
    snapshot: &Value,
    unit: BigDecimal,
    ms: i64,
    per_request: bool,
) -> Option<AccountQuote> {
    let rate = account_rate(snapshot)?;
    let model = input.model.as_str()?;
    let custom = channel
        .filter(|_| !model.is_empty())
        .and_then(|c| c.account_price(input.source_account_id, Some(group), model))
        .filter(|rule| matches!(rule.billing_mode.as_str(), "per_request" | "image"))
        .and_then(|rule| rule.units.per_request_price.as_ref());
    if let Some(price) = custom {
        let price = number(price)?;
        if price > 0 {
            return Some(AccountQuote {
                cost: metered_amount(price, rate, 60_000, false)?,
                custom_price: true,
            });
        }
    }
    Some(AccountQuote {
        cost: metered_amount(unit, rate, ms, per_request)?,
        custom_price: false,
    })
}

// Missing and null strings decode to empty Go struct fields in a frozen
// snapshot. An absent snapshot has already gone through source hydration.
fn snapshot_string<'a>(snapshot: &'a Value, name: &str) -> Option<&'a str> {
    match &snapshot[name] {
        Value::Null => Some(""),
        other => other.as_str(),
    }
}

// The original group selects the customer funding route. A linked subscription
// can still receive a dynamic charge even when that group uses wallet billing.
enum Funding {
    Wallet,
    Linked {
        subscription_group: bool,
        active: bool,
    },
    InvalidSnapshot,
    SubscriptionUnavailable,
    SubscriptionOwnerMismatch,
}

impl Funding {
    fn uses_wallet(&self) -> bool {
        matches!(
            self,
            Self::Wallet
                | Self::Linked {
                    subscription_group: false,
                    ..
                }
        )
    }

    fn subscription_charge(&self, dynamic: bool) -> bool {
        matches!(self, Self::Linked { subscription_group, .. } if *subscription_group || dynamic)
    }

    fn route(&self, cost: Amount, dynamic: bool) -> BillingRoute {
        match self {
            Self::Linked { active: false, .. }
                if cost.units() > 0 && self.subscription_charge(dynamic) =>
            {
                BillingRoute::SubscriptionInactive
            }
            Self::Wallet
            | Self::Linked {
                subscription_group: false,
                ..
            } => BillingRoute::Wallet,
            Self::Linked { .. } => BillingRoute::Subscription,
            Self::InvalidSnapshot => BillingRoute::InvalidSnapshot,
            Self::SubscriptionUnavailable => BillingRoute::SubscriptionUnavailable,
            Self::SubscriptionOwnerMismatch => BillingRoute::SubscriptionOwnerMismatch,
        }
    }
}

async fn funding(
    db: &mut SqliteConnection,
    input: &Input<'_>,
    snapshot: &Value,
) -> Result<Funding> {
    let (Some(id), Some(kind)) = (
        snapshot_string(snapshot, "SubscriptionID"),
        snapshot_string(snapshot, "SubscriptionType"),
    ) else {
        return Ok(Funding::InvalidSnapshot);
    };
    if id.is_empty() {
        return Ok(Funding::Wallet);
    }
    let Ok(id) = Uuid::parse_str(id) else {
        return Ok(Funding::InvalidSnapshot);
    };
    // billLiveCall loads a referenced subscription even for a standard group.
    // For subscription groups, check positive-charge eligibility at sample time.
    let row: Option<(String, bool, i64)> = sqlx::query_as(
        "SELECT s.user_id, s.status='active' AND g.id IS NOT NULL, s.expires_at_us
         FROM user_subscriptions s LEFT JOIN groups g ON g.id=s.group_id AND g.deleted_at IS NULL
         WHERE s.id=? AND s.deleted_at IS NULL",
    )
    .bind(id.to_string())
    .fetch_optional(db)
    .await?;
    let Some((owner, active, expires_us)) = row else {
        return Ok(Funding::SubscriptionUnavailable);
    };
    if owner != input.user_id {
        return Ok(Funding::SubscriptionOwnerMismatch);
    }
    Ok(Funding::Linked {
        subscription_group: kind == "subscription",
        active: active && i128::from(expires_us) > i128::from(input.sampled_ms) * 1000,
    })
}

async fn quote(db: &mut SqliteConnection, input: &Input<'_>, ms: i64) -> Result<Option<Quote>> {
    let Some((snapshot, hydrated)) = input.price_snapshot() else {
        return Ok(None);
    };
    let (Some(group), Some(model), Some(rate)) = (
        snapshot["GroupID"]
            .as_str()
            .and_then(|id| id.parse::<Uuid>().ok()),
        input
            .billing_model
            .as_deref()
            .or_else(|| {
                input
                    .model
                    .as_str()
                    .filter(|_| input.plain_openai_account == Some(true))
            })
            .map(str::trim)
            .filter(|m| !m.is_empty()),
        match &snapshot["RateMultiplier"] {
            Value::Null => Some(BigDecimal::from(0)),
            Value::Number(n) => number(n),
            _ => None,
        },
    ) else {
        return Ok(None);
    };
    if snapshot["Platform"] != "openai" {
        return Ok(None);
    }
    let group = group.to_string();
    let valid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM personal_keys k
        JOIN users u ON u.id=k.user_id JOIN groups g ON g.id=? AND g.platform='openai'
        WHERE k.id=? AND u.id=? AND k.deleted_at IS NULL AND u.deleted_at IS NULL AND g.deleted_at IS NULL)")
        .bind(&group).bind(input.key_id).bind(input.user_id).fetch_one(&mut *db).await?;
    if !valid {
        return Ok(None);
    }
    // billLiveCall builds a group without model cards. Only channel cards
    // override its frozen audio rate, even if the group has since been edited.
    let channel = model_channels::billing_channel(db, Some(&group)).await?;
    let rule = channel
        .as_ref()
        .and_then(|c| c.price("openai", model))
        .filter(|r| r.billing_mode == "per_request");
    let per_request = rule.is_some();
    let Some(unit) = unit_price(rule, &snapshot) else {
        return Ok(None);
    };
    let initially_positive = unit > 0 && rate > 0 && (ms > 0 || per_request);
    let Some(cost) = metered_amount(unit.clone(), rate, ms, per_request) else {
        return Ok(None);
    };
    let funding = funding(db, input, &snapshot).await?;
    let standard = metered_amount(unit.clone(), 1.into(), ms, per_request);
    let account = account_quote(
        channel.as_ref(),
        &group,
        input,
        &snapshot,
        unit.clone(),
        ms,
        per_request,
    );
    let projected = match standard {
        Some(standard) => {
            dynamic::project(
                db,
                dynamic::Inputs {
                    plan: &snapshot["RatePlan"],
                    owner: input.user_id,
                    standard,
                    initial: cost,
                    account: account.as_ref().map(|q| q.cost),
                    wallet_charge: initially_positive,
                    route: &funding.route(Amount::default(), false),
                },
            )
            .await?
        }
        None => None,
    };
    let dynamic = matches!(projected, Some(dynamic::Price::Dynamic { .. }));
    let final_cost = projected.as_ref().map(dynamic::Price::cost);
    let route = match (&funding, final_cost) {
        // A linked, expired subscription blocks an atomic posting only if the
        // completed price calculation actually assigns it a positive charge.
        (Funding::Linked { active: false, .. }, None) => {
            BillingRoute::SubscriptionChargeUndetermined
        }
        _ => funding.route(final_cost.unwrap_or_default(), dynamic),
    };
    let postings = final_cost.and_then(|actual| {
        postings::charges(
            &snapshot,
            &funding,
            &route,
            actual,
            dynamic,
            initially_positive,
            || metered_amount(unit, account_rate(&snapshot)?, ms, per_request),
        )
    });
    let simple_windows = postings::simple_windows(&snapshot, &funding, cost);
    Ok(Some(Quote {
        simple_windows,
        postings,
        cost,
        per_request,
        hydrated,
        route,
        account,
        projected,
    }))
}

impl Store {
    pub async fn preview_live_prices(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
    ) -> Result<Preview> {
        let mut tx = db.begin().await?;
        let mut after = Vec::<u8>::new();
        let mut summary = Preview::default();
        loop {
            let rows = sqlx::query_as::<_, Row>(
                "SELECT p.*, EXISTS(SELECT 1 FROM usage_billing_keys b
                WHERE b.request_tag=p.request_tag) AS has_receipt, EXISTS(
                    SELECT 1 FROM legacy_live_request_usage u WHERE u.request_id=lower(hex(p.call_hash))
                    AND (u.key_id=p.key_id OR u.raw_kind=5)) AS has_usage
                FROM legacy_live_billing_inputs p WHERE p.source_id=? AND p.call_hash>?
                ORDER BY p.call_hash LIMIT 64",
            )
            .bind(source.to_string())
            .bind(&after)
            .fetch_all(&mut *tx)
            .await?;
            if rows.is_empty() {
                break;
            }
            for row in rows {
                after = row.call_hash;
                let hash = hex::encode(&after);
                let aad = format!("live-billing/{source}/{hash}");
                let clear = self
                    .archive_open(&aad, &row.envelope)
                    .map_err(|_| anyhow::anyhow!("cannot open Live price input"))?;
                let input: Input = serde_json::from_slice(&clear)
                    .ok()
                    .context("invalid Live price input")?;
                ensure!(
                    input.call_hash == hash
                        && input.key_id == row.key_id
                        && input.source_account_id == row.source_account_id
                        && input.receipt_state == row.receipt_state
                        && self.billing_request_tag(&hash) == row.request_tag,
                    "Live price input index differs"
                );
                if input.receipt_state != "none_observed" || row.has_receipt || row.has_usage {
                    summary.receipt_or_uncertain += 1;
                    if input.receipt_state == "none_observed" && !row.has_receipt && row.has_usage {
                        summary.candidate_usage_without_receipt += 1;
                    }
                    continue;
                }
                let Some((start, end)) = input
                    .created_ms
                    .zip(input.expires_ms)
                    .filter(|(s, e)| *s > 0 && s <= e && *s <= input.sampled_ms)
                else {
                    summary.missing_inputs += 1;
                    continue;
                };
                if end > input.sampled_ms {
                    summary.media_unexpired += 1;
                    continue;
                }
                match quote(&mut tx, &input, end - start).await? {
                    Some(Quote {
                        cost,
                        per_request,
                        hydrated,
                        route,
                        account,
                        projected,
                        postings,
                        simple_windows,
                    }) => {
                        summary.simple_mode_postings.record(simple_windows)?;
                        summary.normal_mode_postings.record(postings)?;
                        summary.candidate_customer_price.record(projected)?;
                        if let Some(account) = account {
                            summary
                                .account_usage
                                .amount
                                .add(account.cost)
                                .context("Live account usage total out of range")?;
                            if account.custom_price {
                                summary.account_usage.custom_price_quotes += 1;
                            } else {
                                summary.account_usage.total_cost_quotes += 1;
                            }
                        } else {
                            summary.account_usage.missing_inputs += 1;
                        }
                        let bucket = summary.billing_routes.entry(route).or_default();
                        bucket.quotes += 1;
                        bucket
                            .before_dynamic_discounts
                            .add(cost)
                            .context("Live preview route total out of range")?;
                        summary.hydrated_quotes += u64::from(hydrated);
                        summary
                            .before_dynamic_discounts
                            .add(cost)
                            .context("Live preview total out of range")?;
                        if per_request {
                            summary.channel_quotes += 1;
                        } else {
                            summary.group_quotes += 1;
                        }
                    }
                    None => summary.missing_inputs += 1,
                }
            }
        }
        tx.commit().await?;
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_missing_or_blank_source_prices_can_be_hydrated() {
        let recovered = json!({"RateMultiplier":2});
        let original = json!({"RateMultiplier":1});
        for (source, expected) in [
            (Value::Null, Some((recovered.clone(), true))),
            (json!("　"), Some((recovered.clone(), true))),
            (json!(original.to_string()), Some((original, false))),
            (json!("{"), None),
            (json!({"base64":"/w=="}), None),
        ] {
            let input = json!({
                "call_hash":"fixture","key_id":"k","source_account_id":"a","receipt_state":"none_observed",
                "user_id":"u","sampled_ms":1,"model":"fixture-live","billing_snapshot":source,
                "hydrated_billing_snapshot":recovered
            });
            let input = Input::deserialize(&input).unwrap();
            assert_eq!(input.price_snapshot(), expected);
        }
    }

    #[test]
    fn realtime_channel_tier_and_zero_duration() {
        let rule: ModelPricing = serde_json::from_value(json!({
            "models":["fixture-live"], "billing_mode":"per_request", "per_request_price":2,
            "intervals":[
                {"min_tokens":0,"tier_label":"REALTIME","per_request_price":3},
                {"min_tokens":0,"tier_label":"realtime","per_request_price":1.25}
            ]
        }))
        .unwrap();
        let snapshot = json!({"RealtimePricePerMin":null});
        for (card, ms, expected) in [
            (Some(&rule), 0, "3.12500000"),
            (Some(&rule), 12_000, "0.62500000"),
            (None, 0, "0.00000000"),
            (None, 60_000, "0.12500000"),
        ] {
            let unit = unit_price(card, &snapshot).unwrap();
            let paid = metered_amount(unit, "2.5".parse().unwrap(), ms, card.is_some()).unwrap();
            assert_eq!(paid.text(), expected);
        }
        for (unit, expected) in [
            (
                "0.00000029999999999999999999999999999999999999999999999",
                "0.00000000",
            ),
            ("0.0000003", "0.00000001"),
        ] {
            assert_eq!(
                metered_amount(unit.parse().unwrap(), 1.into(), 1000, false)
                    .unwrap()
                    .text(),
                expected
            );
        }
    }
}
