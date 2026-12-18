//! Meter Grok voice calls and share a billing identity with imported usage.
use crate::{Store, personal_keys::crypto};

impl Store {
    pub fn grok_voice_billing_tag(&self, stable: &str) -> anyhow::Result<(&'static str, Vec<u8>)> {
        let mode = if stable.starts_with("grok_audio:") {
            "http"
        } else if stable.starts_with("grok_realtime:") {
            "realtime"
        } else {
            anyhow::bail!("invalid voice billing namespace");
        };
        Ok((mode, self.billing_request_tag(stable)))
    }
    #[cfg(feature = "legacy-postgres")]
    pub fn grok_voice_billing_fingerprint(&self, value: &str) -> Vec<u8> {
        crypto::digest(
            &self.1,
            b"grok-voice/legacy-fingerprint/v1",
            value.trim().as_bytes(),
        )
    }
}

use super::{
    Error, Gateway, Result, images, messages,
    profit::RequestPricing,
    settlement,
    tariff::group::{amount, decimal},
    usage,
};
use crate::{accounts::openai_ws::Account, groups, model_channels, wallet::Amount};
use bigdecimal::BigDecimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
mod measure;
pub(super) use measure::Input;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    Tts,
    Stt,
    Realtime,
}
impl Mode {
    fn divisor(self) -> u32 {
        match self {
            Self::Tts => 1_000_000,
            Self::Stt => 3600,
            Self::Realtime => 60,
        }
    }

    fn group_unit(self, config: &Value) -> Result<BigDecimal> {
        let (field, default) = match self {
            Self::Realtime => ("audio_realtime_price_per_min", BigDecimal::new(5.into(), 2)),
            Self::Tts => ("audio_tts_price_per_million_chars", BigDecimal::from(15)),
            Self::Stt => ("audio_stt_price_per_hour", BigDecimal::new(1.into(), 1)),
        };
        Ok(config[field]
            .as_number()
            .map(decimal)
            .transpose()?
            .unwrap_or(default))
    }

    pub(super) fn path(self) -> &'static str {
        match self {
            Self::Tts => "tts",
            Self::Stt => "stt",
            Self::Realtime => "realtime",
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Quote {
    mode: Mode,
    endpoint: String,
    unit: BigDecimal,
    account_cost: Option<BigDecimal>,
    billing_mode: String,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Meter {
    pub quantity: BigDecimal,
    request_id: String,
}
impl Quote {
    pub(super) fn costs(
        &self,
        quantity: &BigDecimal,
        rate: i64,
    ) -> Result<(BigDecimal, Amount, Option<BigDecimal>)> {
        if self.unit < 0 || quantity < &BigDecimal::from(0) || rate < 0 {
            return Err(Error::storage());
        }
        let base = &self.unit * quantity / self.mode.divisor();
        let paid = amount(&base * BigDecimal::new(rate.into(), 8))?;
        Ok((base, paid, self.account_cost.clone()))
    }
}

struct CustomerPrice {
    user: String,
    group: String,
    subscription: Option<String>,
    estimate: Amount,
    unit: BigDecimal,
    billing_mode: &'static str,
    rate: i64,
    rule: Option<String>,
}

pub(super) struct Operation {
    endpoint: &'static str,
    payload_tag: Vec<u8>,
    customer: Option<CustomerPrice>,
}
impl Operation {
    pub(super) fn new(endpoint: &'static str, tag: Vec<u8>) -> Self {
        Self {
            endpoint,
            payload_tag: tag,
            customer: None,
        }
    }
}
pub(super) struct Receipt {
    id: String,
    key_id: String,
    quote: Quote,
    rate: i64,
    sub: bool,
}

impl Receipt {
    pub(super) async fn reserve(
        g: &Gateway,
        auth: &mut usage::Authorized,
        account: &Account,
        pricing: &RequestPricing,
        input: &Input,
        operation: &mut Operation,
    ) -> Result<Self> {
        let simple = g.store.8.simple_mode;
        let group = auth.row.group_id.as_deref();
        let channel = model_channels::billing_channel(&mut auth.tx, group).await?;
        let name = input.model.as_deref().unwrap_or(input.mode.path());
        let group_id = group.ok_or_else(Error::storage)?;
        if operation.customer.is_none() {
            let cfg: Value =
                serde_json::from_str(auth.row.group_config.as_deref().unwrap_or("{}"))?;
            let tiers = auth.row.grok_media_tiers()?;

            let find_price = |model: &str| {
                groups::matched_price(tiers.model_pricing.as_deref().unwrap_or_default(), model)
                    .or_else(|| channel.as_ref()?.price("grok", model))
                    .filter(|r| r.billing_mode == "per_request")
            };
            let group_unit = input.mode.group_unit(&cfg)?;
            let configured = find_price(name);
            let unit = if let Some(rule) = configured {
                let labeled = rule
                    .labeled_request_price(input.mode.path())
                    .map(decimal)
                    .transpose()?
                    .filter(|n| n > &BigDecimal::from(0));
                labeled
                    .or(rule
                        .price_intervals()
                        .find(|(min, max, _)| *min < 0 && max.is_none_or(|n| n >= 0))
                        .and_then(|(_, _, units)| units.per_request_price.as_ref())
                        .map(decimal)
                        .transpose()?
                        .filter(|n| n > &BigDecimal::from(0)))
                    .or(rule
                        .units
                        .per_request_price
                        .as_ref()
                        .map(decimal)
                        .transpose()?)
                    .unwrap_or_default()
            } else {
                group_unit.clone()
            };
            let (rate, rule) = if let Some(plan) = pricing.frozen() {
                (
                    plan.price.rate_e8,
                    plan.price
                        .rule
                        .as_ref()
                        .map(serde_json::to_string)
                        .transpose()?,
                )
            } else {
                let (rate, rule) = groups::message_rate(
                    &mut auth.tx,
                    &auth.row.user_id,
                    group,
                    pricing.at.with_timezone(&auth.zone),
                )
                .await
                .map_err(|_| Error::storage())?;
                (rate, rule.as_ref().map(serde_json::to_string).transpose()?)
            };
            let billing_mode = if unit == 0 && configured.is_none() {
                "token"
            } else {
                "per_request"
            };
            // Admission prices the operation ("realtime" for one minute), independently
            // of the session model and the labeled tier used for the final charge.
            let highest = |model: &str| -> Result<BigDecimal> {
                let Some(rule) = find_price(model) else {
                    return Ok(group_unit.clone());
                };
                let mut price = group_unit.clone();
                for n in rule.units.per_request_price.iter().chain(
                    rule.price_intervals()
                        .filter_map(|(_, _, u)| u.per_request_price.as_ref()),
                ) {
                    price = price.max(decimal(n)?);
                }
                Ok(price)
            };
            let estimate = if simple {
                Amount::default()
            } else {
                let operation_model = input.mode.path();
                let mut reservation_unit = highest(operation_model)?;
                if let Some(channel) = &channel {
                    let routing = model_channels::routing(&mut auth.tx, group).await?;
                    if let Some(mapped) = routing.mapped("grok", operation_model)
                        && (channel.source != model_channels::BillingSource::Requested
                            || reservation_unit == 0)
                    {
                        reservation_unit = reservation_unit.max(highest(mapped)?);
                    }
                }
                amount(
                    reservation_unit * input.estimate() / input.mode.divisor()
                        * BigDecimal::new(rate.into(), 8),
                )?
            };
            operation.customer = Some(CustomerPrice {
                user: auth.row.user_id.clone(),
                group: group_id.into(),
                subscription: auth.subscription_id.clone(),
                unit,
                estimate,
                billing_mode,
                rate,
                rule,
            });
        }
        let price = operation.customer.as_ref().ok_or_else(Error::storage)?;
        if price.user != auth.row.user_id
            || price.group != group_id
            || price.subscription != auth.subscription_id
        {
            return Err(Error::new(
                409,
                "conflict_error",
                "Voice billing principal changed",
            ));
        }
        let account_cost = channel
            .as_ref()
            .and_then(|c| c.account_price(&account.id, group, name))
            .filter(|r| matches!(r.billing_mode.as_str(), "image" | "per_request"))
            .and_then(|r| r.units.per_request_price.as_ref())
            .map(decimal)
            .transpose()?
            .filter(|n| n > &BigDecimal::from(0));
        let quote = Quote {
            mode: input.mode,
            endpoint: operation.endpoint.to_owned(),
            unit: price.unit.clone(),
            account_cost,
            billing_mode: price.billing_mode.into(),
        };
        let rate = price.rate;
        let sub = auth.subscription_id.is_some();
        let estimate = price.estimate;
        let (slots, account_rate): (i64, i64) = sqlx::query_as(
            "SELECT concurrency,rate_units FROM upstream_account_data WHERE account_id=?",
        )
        .bind(&account.id)
        .fetch_one(&mut *auth.tx)
        .await?;
        messages::check_capacity(
            &mut auth.tx,
            &auth.row.user_id,
            &account.id,
            slots,
            (!sub && !simple).then_some(estimate),
        )
        .await?;
        let total = usage::limit(auth.policy.quota.as_ref())? > 0;
        let windows = usage::limit(auth.policy.rate_limit_5h.as_ref())? > 0
            || usage::limit(auth.policy.rate_limit_1d.as_ref())? > 0
            || usage::limit(auth.policy.rate_limit_7d.as_ref())? > 0;
        let id = uuid::Uuid::now_v7().to_string();
        let pending = crypto::digest(&g.store.1, b"grok-voice/pending/v1", id.as_bytes());
        sqlx::query(
            "INSERT INTO message_calls(ip_address,id,user_id,key_id,account_id,group_id,subscription_id,request_tag,payload_tag,explicit_id,
            model,requested_model,rate_e8,account_rate_e4,meter_total,meter_windows,meter_account,timezone,estimate,created_us,
            state,tariff,price_version,responses_http_stream,chat_platform,channel_id,account_stats_source,dynamic_rule,voice_quote,voice_simple)
            VALUES(?, ?,?,?,?,?,?,?,?,1,?,?,?,?,?,?,?,?,?,?,'sending','responses-mini-v1','grok-voice-v1',0,'grok',?,?,?,?,?)",
        )
        .bind(auth.client_ip.map(|ip| ip.to_string()))
        .bind(&id)
        .bind(&auth.row.user_id)
        .bind(&auth.row.id)
        .bind(&account.id)
        .bind(group)
        .bind(&auth.subscription_id)
        .bind(pending)
        .bind(&operation.payload_tag)
        .bind(name)
        .bind(name)
        .bind(rate)
        .bind(account_rate)
        .bind(!simple && total)
        .bind(windows && (!simple || g.store.8.simple_mode_key_rate_limit_enabled))
        .bind(!simple && account.meter_quota)
        .bind(g.zone.name())
        .bind(estimate.text())
        .bind(auth.now.timestamp_micros())
        .bind(channel.as_ref().map(|c| &c.id))
        .bind(channel.as_ref().map(|c| if c.use_customer_cost { "customer" } else { "catalog" }))
        .bind(price.rule.as_deref().filter(|_| !simple))
        .bind(serde_json::to_string(&quote)?)
        .bind(simple)
        .execute(&mut *auth.tx)
        .await?;
        sqlx::query("UPDATE upstream_account_data SET last_used_us=? WHERE account_id=?")
            .bind(auth.now.timestamp_micros())
            .bind(&account.id)
            .execute(&mut *auth.tx)
            .await?;
        Ok(Self {
            id,
            key_id: auth.row.id.clone(),
            quote,
            rate,
            sub,
        })
    }
    pub(super) async fn discard(&self, g: &Gateway) -> Result<()> {
        sqlx::query("DELETE FROM message_calls WHERE id=? AND state='sending'")
            .bind(&self.id)
            .execute(&g.store.0)
            .await?;
        Ok(())
    }

    pub(super) async fn complete(
        &self,
        g: &Gateway,
        input: &Input,
        bytes: &[u8],
        elapsed: Duration,
        upstream_id: Option<&str>,
        private: bool,
    ) -> Result<()> {
        let quantity = input.measured(bytes, elapsed)?;
        if quantity == 0 {
            return self.discard(g).await;
        }
        let raw = upstream_id.unwrap_or(&self.id);
        let prefix = if self.quote.mode == Mode::Realtime {
            "grok_realtime:"
        } else {
            "grok_audio:"
        };
        let stable = if raw.starts_with(prefix) {
            raw.to_owned()
        } else {
            format!("{prefix}{raw}")
        };
        let (_, tag) = g
            .store
            .grok_voice_billing_tag(&stable)
            .map_err(|_| Error::storage())?;
        let public = if private || stable.len() > 255 {
            format!("{prefix}{}", hex::encode(&tag))
        } else {
            stable.clone()
        };
        let (base, paid, _) = self.quote.costs(&quantity, self.rate)?;
        let meter = serde_json::to_string(&Meter {
            quantity: quantity.normalized(),
            request_id: public,
        })?;
        let base = images::base_text(&base, self.sub)?;
        let mut tx = g.store.0.begin_with("BEGIN IMMEDIATE").await?;
        let historical: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legacy_grok_voice_charges WHERE key_id=?1 AND request_tag=?2)
            OR EXISTS(SELECT 1 FROM legacy_usage_history WHERE key_id=?1 AND ((doc->>'request_id') GLOB 'grok_audio:*' OR (doc->>'request_id') GLOB 'grok_realtime:*') AND doc->>'request_id'=?3) OR EXISTS(SELECT 1 FROM removed_usage_charges WHERE key_id=?1 AND request_id=?3)",
        )
        .bind(&self.key_id).bind(&tag).bind(&stable).fetch_one(&mut *tx).await?;
        let previous: Option<(String, bool)> = sqlx::query_as(
            "SELECT p.id, p.payload_tag=c.payload_tag AND p.user_id=c.user_id AND p.account_id=c.account_id
                AND p.group_id IS c.group_id AND p.subscription_id IS c.subscription_id AND p.model=c.model
                AND p.rate_e8=c.rate_e8 AND p.account_rate_e4=c.account_rate_e4
                AND p.voice_simple=c.voice_simple AND (c.voice_simple=0 OR p.meter_windows=c.meter_windows)
                AND p.dynamic_rule IS c.dynamic_rule AND p.channel_id IS c.channel_id
                AND p.account_stats_source IS c.account_stats_source AND p.base_cost=?
                AND json_remove(p.voice_quote,'$.endpoint')=json_remove(c.voice_quote,'$.endpoint')
                AND json_extract(p.voice_meter,'$.quantity')=json_extract(?,'$.quantity')
             FROM message_calls p JOIN message_calls c ON c.id=? WHERE p.key_id=? AND p.request_tag=?",
        )
        .bind(&base).bind(&meter).bind(&self.id).bind(&self.key_id).bind(&tag)
        .fetch_optional(&mut *tx).await?;
        let recorded = super::billing_keys::recorded(&mut tx, &self.key_id, &tag).await?;
        if historical || recorded || previous.is_some() {
            sqlx::query("DELETE FROM message_calls WHERE id=? AND state='sending'")
                .bind(&self.id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            if let Some((id, true)) = previous
                && !historical
            {
                return settlement::settle(&g.store, &id)
                    .await
                    .map_err(|_| Error::storage());
            }
            return Err(Error::new(
                409,
                "conflict_error",
                "Voice billing request ID already recorded",
            ));
        }
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let n = sqlx::query(
            "UPDATE message_calls SET request_tag=?,voice_meter=?,state='metered',input_tokens=0,output_tokens=0,base_cost=?,actual_cost=?,measured_us=?,duration_ms=?
            WHERE id=? AND state='sending'",
        ).bind(&tag).bind(meter).bind(base).bind(paid.text()).bind(now).bind(i64::try_from(elapsed.as_millis()).map_err(|_|Error::storage())?)
            .bind(&self.id).execute(&mut *tx).await?.rows_affected();
        if n != 1 {
            return Err(Error::storage());
        }
        tx.commit().await?;
        settlement::settle(&g.store, &self.id)
            .await
            .map_err(|_| Error::storage())
    }
}
