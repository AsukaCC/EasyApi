use super::{Error, INCOMPLETE, Result};
use crate::groups::point_number;
use chrono::{DateTime, SecondsFormat};
use serde_json::{Value, json};

#[derive(sqlx::FromRow)]
pub(super) struct Record {
    pub(super) id: String,
    public_request_id: String,
    kind: String,
    pub user_id: String,
    key_id: String,
    account_id: String,
    pub group_id: Option<String>,
    subscription_id: Option<String>,
    mode: String,
    video_meter: Option<String>,
    image_output: Option<String>,
    generated_image_tokens: i64,
    gemini_image_count: i64,
    gemini_image_size: Option<String>,
    gemini_input_size: Option<String>,
    requested_model: Option<String>,
    requested_reasoning_effort: Option<String>,
    reasoning_effort: Option<String>,
    #[sqlx(flatten)]
    images: crate::personal_keys::gateway::ImageTokens,
    input_tokens: i64,
    output_tokens: i64,
    cached_input: i64,
    anthropic_stream: bool,
    responses_http_stream: Option<bool>,
    native_compaction_v2: bool,
    cache_ttl_overridden: bool,
    endpoint: String,
    first_token_ms: Option<i64>,
    #[sqlx(flatten)]
    cache: crate::personal_keys::gateway::HaikuCache,
    #[sqlx(flatten)]
    writes: crate::personal_keys::gateway::CacheWrites,
    tariff: String,
    price_version: Option<String>,
    group_text_quote: Option<String>,
    responses_service_tier: Option<crate::personal_keys::gateway::ServiceTier>,
    requested_service_tier: Option<crate::personal_keys::gateway::ServiceTier>,
    observed_service_tier: Option<crate::personal_keys::gateway::ServiceTier>,
    rate_e8: i64,
    final_rate_e4: Option<i64>,
    account_rate_e4: i64,
    pub(super) account_stats_cost: Option<String>,
    base_cost: String,
    actual_cost: String,
    duration_ms: Option<i64>,
    measured_us: i64,
    key_name: Option<String>,
    ip_address: Option<String>,
}
impl Record {
    pub fn dto(&self, list: bool) -> Result<Value> {
        let model = self.requested_model.as_deref().ok_or(INCOMPLETE)?;
        let time = DateTime::from_timestamp_micros(self.measured_us).ok_or(Error::Storage)?;
        let base = super::repo::cost_e10(&self.base_cost, false)?;
        let account_base = self
            .account_stats_cost
            .as_deref()
            .map(|s| super::repo::cost_e10(s, true))
            .transpose()?
            .unwrap_or(base);
        let paid = super::repo::cost_e10(&self.actual_cost, false)?;
        use crate::personal_keys::gateway::Tariff;
        let tariff = Tariff::from_receipt(&self.tariff, self.price_version.as_deref())
            .ok_or(Error::Storage)?;
        let responses = tariff != Tariff::Messages;
        let ws = self.kind == "ws_v2" || responses && self.responses_http_stream.is_none();
        let stream = ws
            || self.kind == "stream"
            || self.anthropic_stream
            || self.responses_http_stream == Some(true);
        let input = self.input_tokens.try_into().map_err(|_| Error::Storage)?;
        let cached = self.cached_input.try_into().map_err(|_| Error::Storage)?;
        let tokens = crate::personal_keys::gateway::TextTokens {
            images: self.images,
            input,
            output: self.output_tokens.try_into().map_err(|_| Error::Storage)?,
            cached,
            writes: self.writes,
        };
        let (input_cost, output_cost, cache_cost, responses_write_cost) =
            tokens.parts(tariff, self.responses_service_tier);
        let (read_cost, write_cost) = self.cache.costs();
        let mut v = json!({"id":self.id,"user_id":self.user_id,"api_key_id":self.key_id,"account_id":self.account_id,
            "request_id":self.public_request_id,"model":model,"group_id":self.group_id,"subscription_id":self.subscription_id,
            "inbound_endpoint":self.endpoint,"created_at":time.to_rfc3339_opts(SecondsFormat::AutoSi,true),
            "input_tokens":self.input_tokens,"output_tokens":self.output_tokens,
            "input_cost":point_number(input_cost,10),"output_cost":point_number(output_cost,10),
            "total_cost":point_number(base,10),"actual_cost":point_number(paid,10),"account_billed_points":point_number(account_base.checked_mul(i128::from(self.account_rate_e4)).ok_or(Error::Storage)?,14),
            "rate_multiplier":self.final_rate_e4.map_or_else(|| point_number(self.rate_e8.into(),8),|rate| point_number(rate.into(),4)),"request_type":self.kind,"billing_type":i8::from(self.subscription_id.is_some()),"billing_mode":"token",
            "cache_read_tokens":self.cached_input+self.cache.haiku_read,"cache_read_cost":point_number(cache_cost+100*read_cost,10),
            "cache_creation_30m_tokens":self.writes.short,"cache_creation_12h_tokens":self.writes.long,"cache_creation_tokens":self.cache.haiku_create+i64::from(self.writes.total),"cache_creation_5m_tokens":self.cache.haiku_5m+i64::from(self.writes.five_minute),"cache_creation_1h_tokens":self.cache.haiku_1h+i64::from(self.writes.one_hour),
            "cache_creation_cost":point_number(100*write_cost+responses_write_cost,10),"duration_ms":self.duration_ms,"first_token_ms":self.first_token_ms,"stream":stream,"openai_ws_mode":ws,"native_compaction_v2":self.native_compaction_v2,"long_context_billing_applied":self.rate_e8 > 0 && tariff.long_context_applies(tokens.full_input()),"cache_ttl_overridden":self.cache_ttl_overridden});
        if let Some(ip) = &self.ip_address {
            v["ip_address"] = json!(ip);
        }
        if self.kind == "test"
            && let Some((session, _)) = self
                .public_request_id
                .strip_prefix("fingerprint:")
                .and_then(|s| s.rsplit_once(':'))
        {
            v["session_id"] = json!(session);
        }
        v["image_input_cost"] = json!(0);
        v["image_input_tokens"] = json!(self.images.input);
        v["image_output_cost"] = json!(0);
        if self.image_output.is_none()
            && let Some(raw) = &self.group_text_quote
        {
            let quote: crate::personal_keys::gateway::GroupTextQuote =
                serde_json::from_str(raw).map_err(|_| Error::Storage)?;
            let tokens = if responses {
                tokens
            } else {
                let mut message = self.cache.text_tokens(tokens.input, tokens.output);
                message.images.generated = self.images.generated;
                message
            };
            let [i, o, r, w, image] = quote.parts(tokens).ok_or(Error::Storage)?;
            v["billing_mode"] = quote.mode().into();
            v["long_context_billing_applied"] = quote.long_applied(tokens, self.rate_e8).into();
            v["input_cost"] = i.into();
            v["image_input_cost"] = image.into();
            v["output_cost"] = o.into();
            if self.images.generated > 0 && quote.mode() == "token" {
                let [text, image] = quote.output_parts(tokens).ok_or(Error::Storage)?;
                v["output_cost"] = text.into();
                v["image_output_cost"] = image.into();
            }
            v["cache_read_cost"] = r.into();
            v["cache_creation_cost"] = w.into();
        }
        v["image_count"] = json!(0);
        v["image_output_tokens"] = json!(self.images.generated);
        for k in [
            "user_agent",
            "image_size",
            "image_input_size",
            "image_output_size",
            "image_size_source",
            "image_size_breakdown",
            "media_type",
        ] {
            v[k] = Value::Null;
        }
        if let Some(size) = &self.gemini_image_size {
            v["image_size"] = json!(size);
            v["image_input_size"] = json!(self.gemini_input_size);
            v["image_count"] = self.gemini_image_count.into();
            if self.gemini_image_count > 0 && self.mode != "token" {
                v["billing_mode"] = json!(self.mode);
                for key in [
                    "input_cost",
                    "output_cost",
                    "image_input_cost",
                    "image_output_cost",
                    "cache_read_cost",
                    "cache_creation_cost",
                ] {
                    v[key] = 0.into();
                }
                v["long_context_billing_applied"] = false.into();
            }
        }
        if let Some(raw) = &self.image_output {
            let meter: crate::image_request::output::MeteredImage =
                serde_json::from_str(raw).map_err(|_| Error::Storage)?;
            let image = meter.output;
            v["billing_mode"] = meter.billing_mode.as_deref().unwrap_or("image").into();
            if let Some(p) = meter.token_costs {
                v["input_cost"] = p.input.into();
                v["output_cost"] = p.output.into();
                v["image_input_cost"] = p.image_input.into();
                v["image_output_cost"] = p.image_output.into();
                v["cache_read_cost"] = p.read.into();
                v["cache_creation_cost"] = p.write.into();
                v["long_context_billing_applied"] = p.long_context.into();
            } else {
                for key in [
                    "input_cost",
                    "output_cost",
                    "image_input_cost",
                    "image_output_cost",
                    "cache_read_cost",
                    "cache_creation_cost",
                ] {
                    v[key] = 0.into();
                }
                v["long_context_billing_applied"] = false.into();
            }
            v["media_type"] = "image".into();
            v["image_count"] = image.count.into();
            v["image_output_tokens"] = self.generated_image_tokens.into();
            v["image_size"] = json!(image.tier);
            v["image_size_source"] = json!(image.source);
            if !image.input_size.is_empty() {
                v["image_input_size"] = image.input_size.into();
            }
            v["image_output_size"] = json!(image.output_size);
            if !image.breakdown.is_empty() {
                v["image_size_breakdown"] = json!(image.breakdown);
            }
        }
        if tariff == Tariff::Audio {
            v["billing_mode"] = self.mode.clone().into();
        }
        if let Some(raw) = &self.video_meter {
            let meter: Value = serde_json::from_str(raw).map_err(|_| Error::Storage)?;
            v["billing_mode"] = "video".into();
            // The pinned panel DTO exposes the billing mode and request ID.
            // Duration and resolution belong to the durable accounting record.
            v["request_id"] = meter["request_id"].clone();
        }
        if let Some(tier) = self.observed_service_tier {
            v["upstream_response_service_tier"] = json!(tier);
            v["requested_service_tier"] = json!(self.requested_service_tier);
        }
        if let Some(tier) = self.responses_service_tier {
            v["service_tier"] = json!(tier);
        }
        if let Some(value) = &self.requested_reasoning_effort {
            v["requested_reasoning_effort"] = json!(value);
        }
        if let Some(value) = &self.reasoning_effort {
            v["reasoning_effort"] = json!(value);
        }
        if list && let Some(name) = &self.key_name {
            v["api_key"] = json!({"id":self.key_id,"user_id":self.user_id,"name":name});
        }
        Ok(v)
    }
}
