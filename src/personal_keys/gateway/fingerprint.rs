//! Price the selected account directly. Fingerprint sampling must never schedule a substitute.
use super::{
    Error, HaikuCache, Result, Tariff, eligibility, messages, profit, response_model::Observation,
    settlement, usage,
};
use crate::Store;
use chrono::{DateTime, Utc};
use serde_json::{Map, Value};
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

    fn price_id(&self) -> Option<&str> {
        match self {
            Self::Anthropic(id) => messages::catalog_price_id(id),
            Self::Bedrock(id) => bedrock_meter(id),
            Self::Vertex(id) => messages::catalog_price_id(id),
            Self::Codex(id) => {
                Tariff::responses_price_id(crate::accounts::model_names::codex_model(id))
            }
        }
    }
}

pub(crate) struct Sample {
    pub account: String,
    pub owner: String,
    pub key: String,
    pub group: String,
    pub platform: &'static str,
    pub model: String,
    pub effort: String,
    pub request_id: String,
    pub endpoint: Option<&'static str>,
    pub native_model: Option<NativeModel>,
    pub meter_account: bool,
}

pub(crate) struct Receipt {
    claim: messages::Claim,
    model: String,
    upstream_model: String,
}

// Bedrock region and API revision identify the transport. Apply native token limits
// only when the Claude model family is explicitly supported by the meter.
fn bedrock_meter(model: &str) -> Option<&str> {
    if messages::priced_v1(model) {
        return Some(model);
    }
    let id = crate::accounts::model_names::bedrock_claude_id(model)?;
    [
        id,
        crate::accounts::model_names::without_bedrock_revision(id),
    ]
    .into_iter()
    .find(|candidate| messages::priced_v1(candidate))
}

impl Sample {
    pub(crate) async fn admit(
        &self,
        store: &Store,
        tx: Transaction<'static, Sqlite>,
        zone: chrono_tz::Tz,
        body: &Map<String, Value>,
        max: Option<u64>,
    ) -> Option<Receipt> {
        self.prepare(store, tx, zone, body, max).await.ok()
    }
    async fn prepare(
        &self,
        store: &Store,
        tx: Transaction<'static, Sqlite>,
        zone: chrono_tz::Tz,
        body: &Map<String, Value>,
        max: Option<u64>,
    ) -> Result<Receipt> {
        let now: DateTime<Utc> = std::time::SystemTime::now().into();
        let mut auth =
            usage::fingerprint_key(tx, &self.owner, &self.key, &self.group, now, zone).await?;

        let mut pricing = profit::MessagesPricing::now(zone);
        pricing.requested_model = self.model.clone();
        let at = pricing.at.timestamp();
        let plan = pricing.user(&mut auth.tx, &auth.row).await?;
        let channel = messages::price_channel(&mut auth.tx, Some(&self.group), None).await?;
        let rules: usage::GroupTiers =
            serde_json::from_str(auth.row.group_admin_config.as_deref().unwrap_or("{}"))?;
        let cfg: Value = serde_json::from_str(auth.row.group_config.as_deref().unwrap_or("{}"))?;
        eligibility::recheck(&mut auth, 1, self.platform, zone).await?;
        let long = cfg
            .get("long_context_pricing_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let native_id = self.native_model.as_ref().map(NativeModel::id);
        let wire_model = match &self.native_model {
            Some(model) => model.price_id().ok_or_else(Error::storage)?,
            None => self.model.as_str(),
        };
        let tariff = if messages::priced_v1(wire_model) {
            Tariff::Messages
        } else {
            Tariff::responses(wire_model)
                .ok_or_else(Error::storage)?
                .with_long_context(long)
                .at_request_time(at, None)
        };
        let max = match max {
            Some(limit) => limit,
            None => tariff
                .limits()
                .and_then(|limits| limits.output_cap(None))
                .ok_or_else(Error::storage)?,
        };
        let effort = (!self.effort.is_empty()).then_some(self.effort.as_str());
        if super::billing_keys::recorded(
            &mut auth.tx,
            &self.key,
            &store.billing_request_tag(&self.request_id),
        )
        .await?
        {
            return Err(Error::storage());
        }
        let token = uuid::Uuid::new_v4().to_string();
        let claim = messages::admit_request(
            store,
            zone,
            &mut auth,
            messages::MeterMode::Fingerprint {
                platform: self.platform,
                upstream: native_id,
            },
            messages::Admission {
                frozen_price: Some(plan),
                price_catalog: messages::Claim::catalog(store, None),
                search_query: None,
                grok_search_endpoint: None,
                image_input: false,
                group_long_context: long,
                pricing_at: at,
                account_long_context: true,
                allow_response_price: true,
                channel,
                group_rules: rules.model_pricing.as_deref().unwrap_or_default(),
                tariff,
                tier: None,
                requested_effort: effort,
                effective_effort: effort,
                free_openai_fast: false,
                channel_model: None,
                billing_model: Some(&self.model),
                missing_price: false,
                quote_model: None,
                chat_platform: None,
                chat_upstream: None,
                responses_http: (tariff != Tariff::Messages).then_some(self.native_model.is_some()),
                responses_upstream: None,
                provider_messages: false,
                native_compaction_v2: false,
                compact: None,
                previous: None,
                token: Some(&token),
                payload: body,
                requested: &self.model,
                target: wire_model,
                account: &self.account,
                meter_account: self.meter_account,
                estimated_input: (serde_json::to_vec(body)?.len() / 4) as u64,
                max,
            },
        )
        .await?;
        sqlx::query(
            "UPDATE message_calls SET fingerprint_request_id=?,fingerprint_endpoint=?,fingerprint_upstream_model=?,fingerprint_platform=? WHERE id=?",
        )
        .bind(&self.request_id)
        .bind(self.endpoint)
        .bind(native_id)
        .bind(self.platform)
        .bind(&claim.id)
        .execute(&mut *auth.tx)
        .await?;
        auth.tx.commit().await?;
        Ok(Receipt {
            claim,
            model: wire_model.to_owned(),
            upstream_model: native_id.unwrap_or(&self.model).to_owned(),
        })
    }
}

#[derive(Default)]
pub(crate) struct Meter {
    pub input: u64,
    pub output: u64,
    pub read: u32,
    pub write: u32,
    pub model: Option<String>,
}
impl Receipt {
    pub(crate) async fn record(
        self,
        store: &Store,
        meter: Meter,
        duration: std::time::Duration,
        first_ms: Option<i64>,
    ) -> bool {
        self.finish(store, meter, duration, first_ms).await.is_ok()
    }
    async fn finish(
        self,
        store: &Store,
        meter: Meter,
        duration: std::time::Duration,
        first_ms: Option<i64>,
    ) -> Result<()> {
        let claim = self.claim;
        let claude = claim.tariff == Tariff::Messages;
        let limits = if claude {
            messages::WireModel::parse(&self.model).map(|m| m.limits())
        } else {
            claim.tariff.limits()
        }
        .ok_or_else(Error::storage)?;
        let mut t = super::TextTokens {
            input: meter.input,
            output: meter.output,
            cached: u64::from(meter.read),
            writes: super::CacheWrites {
                total: meter.write,
                ..Default::default()
            },
            ..Default::default()
        };
        let input = t
            .input
            .checked_add(t.cached)
            .and_then(|n| n.checked_add(u64::from(t.writes.total)))
            .ok_or_else(Error::storage)?;
        if !limits.contains(input, t.output) {
            return Err(Error::storage());
        }
        if claude {
            t = HaikuCache {
                haiku_read: meter.read.into(),
                haiku_create: meter.write.into(),
                ..Default::default()
            }
            .text_tokens(t.input, t.output);
        }
        let mut observed = Observation::default();
        observed.openai(&serde_json::json!({"model":meter.model}), |_| false);
        let adopted = claim.response_quote(&observed, t, None);
        let (base, actual) = claim.receipt_cost(adopted.as_ref().unwrap_or(&claim.quote), t, 0)?;
        let now: DateTime<Utc> = std::time::SystemTime::now().into();
        let done=sqlx::query("UPDATE message_calls SET state='metered',measured_us=?,duration_ms=?,first_token_ms=?,input_tokens=?,output_tokens=?,
            cached_input=?,responses_write=?,haiku_read=?,haiku_create=?,base_cost=?,actual_cost=?,
            response_price_quote=?,response_model=?,response_model_mismatch=?,response_model_conflict=0
            WHERE id=? AND state='sending' AND fingerprint_request_id IS NOT NULL")
            .bind(now.timestamp_micros()).bind(duration.as_millis() as i64).bind(first_ms).bind(t.input as i64).bind(t.output as i64)
            .bind(if claude{0}else{meter.read}).bind(if claude{0}else{meter.write})
            .bind(if claude{meter.read}else{0}).bind(if claude{meter.write}else{0}).bind(base).bind(actual)
            .bind(adopted.as_ref().map(serde_json::to_string).transpose()?).bind(observed.model()).bind(observed.mismatch(&self.upstream_model))
            .bind(&claim.id).execute(&store.0).await?;
        if done.rows_affected() != 1 {
            return Err(Error::storage());
        }
        settlement::settle(store, &claim.id)
            .await
            .map_err(|_| Error::storage())?;
        Ok(())
    }
}
