pub(super) mod dynamic;
use crate::{
    Store,
    groups::key_limit_units,
    personal_keys::{crypto, dto::Policy},
    usage_history::postgres_wall,
    wallet::{Amount, DebitOutcome, UsageDebit, apply_usage_debit},
};
use anyhow::{Context, ensure};
use bigdecimal::BigDecimal;
use chrono::{DateTime, Days, Utc};
use chrono_tz::Tz;
use sqlx::{FromRow, SqliteConnection};

#[derive(FromRow)]
struct Charge {
    antigravity_messages: bool,
    antigravity_image_output: u32,
    gemini_upstream: Option<String>,
    gemini_simple: bool,
    media_simple: bool,
    voice_simple: bool,
    messages_simple: bool,
    chat_simple: bool,
    responses_simple: bool,
    ws_simple: bool,
    embeddings_simple: bool,
    alpha_search_simple: bool,
    grok_search_simple: bool,
    search_quota_platform: Option<String>,
    gemini_stream: bool,
    gemini_image_count: i64,
    gemini_image_quote: Option<String>,
    fingerprint_platform: Option<String>,
    web_search_emulated: bool,
    embedding_image_input: Option<u32>,
    voice_meter: Option<String>,
    voice_quote: Option<String>,
    video_meter: Option<String>,
    responses_image_quote: Option<String>,
    image_quote: Option<String>,
    image_output: Option<String>,
    generated_image_tokens: i64,
    chat_platform: Option<String>,
    grok_search_price_per_1k: Option<String>,
    grok_search_count: i64,
    #[sqlx(flatten)]
    images: super::ImageTokens,
    responses_upstream: Option<String>,
    provider_messages: bool,
    user_id: String,
    group_id: Option<String>,
    dynamic_rule: Option<String>,
    subscription_id: Option<String>,
    key_id: String,
    request_tag: Vec<u8>,
    payload_tag: Vec<u8>,
    state: String,
    meter_total: bool,
    meter_windows: bool,
    meter_account: bool,
    account_rate_e4: i64,
    timezone: String,
    measured_us: i64,
    actual_cost: String,
    model: String,
    vertex_upstream_model: Option<String>,
    bedrock_upstream_model: Option<String>,
    account_id: String,
    rate_e8: i64,
    input_tokens: i64,
    output_tokens: i64,
    cached_input: i64,
    haiku_cache_version: i64,
    #[sqlx(flatten)]
    cache: super::HaikuCache,
    #[sqlx(flatten)]
    writes: super::CacheWrites,
    tariff: String,
    price_version: Option<String>,
    group_text_quote: Option<String>,
    responses_catalog_quote: Option<String>,
    responses_account_catalog_quote: Option<String>,
    haiku_text_quote: Option<String>,
    haiku_account_catalog_quote: Option<String>,
    channel_id: Option<String>,
    channel_mapped_model: Option<String>,
    account_stats_source: Option<String>,
    account_catalog_version: Option<String>,
    account_stats_quote: Option<String>,
    priority_at_standard: bool,
    responses_service_tier: Option<super::ServiceTier>,
    observed_service_tier: Option<super::ServiceTier>,
    settled_service_tier: Option<super::ServiceTier>,
    tier_price_quote: Option<String>,
    billing_model: Option<String>,
    response_price_quote: Option<String>,
    response_model: Option<String>,
    metered_response_model: Option<String>,
    response_model_conflict: Option<bool>,
    base_cost: String,
}

impl Charge {
    fn account_cost(
        &self,
        tokens: super::TextTokens,
        tariff: super::Tariff,
        quote: Option<&super::GroupTextQuote>,
        base: Amount,
        search: &BigDecimal,
    ) -> anyhow::Result<Option<BigDecimal>> {
        use super::tariff::account_stats::StatsQuote;
        use num_traits::Zero;
        let Some(source) = self.account_stats_source.as_deref() else {
            return Ok(None);
        };
        if let Some(raw) = &self.account_stats_quote {
            let custom = serde_json::from_str::<StatsQuote>(raw)?;
            let cache = (tariff == super::Tariff::Messages).then_some(&self.cache);
            let cost = if self.antigravity_image_output > 0 {
                // The provider's account rule prices total output and image tokens independently.
                let mut account_tokens = tokens;
                account_tokens.images.generated = 0;
                custom.media_cost(account_tokens, cache, 1, self.antigravity_image_output)
            } else if self.gemini_image_count > 0 {
                custom.media_cost(
                    tokens,
                    cache,
                    self.gemini_image_count.try_into()?,
                    tokens.images.generated,
                )
            } else {
                custom.cost(tokens, cache)
            };
            if let Some(value) = cost {
                return Ok(Some(value));
            }
        }
        if source == "customer"
            && let Some(q) = quote
        {
            let exact = q.base_decimal(tokens) + search;
            if exact.is_zero() {
                return Ok(None);
            }
            return Ok(Some(exact));
        }
        if let Some(snapshot) = self
            .haiku_account_catalog_quote
            .as_ref()
            .or(self.responses_account_catalog_quote.as_ref())
        {
            let quote: super::GroupTextQuote = serde_json::from_str(snapshot)?;
            let cost = quote.base_decimal(tokens);
            return if cost.is_zero() {
                Ok(None)
            } else {
                Ok(Some(cost))
            };
        }
        let raw = if tariff == super::Tariff::Messages {
            // The supported Haiku catalog prices are exact in wallet units, including cache.
            if self.haiku_text_quote.is_some() {
                let (catalog, _) = self
                    .cache
                    .cost(tokens.input, tokens.output, 100_000_000)
                    .ok()
                    .context("invalid Haiku catalog cost")?;
                catalog.units() * 100
            } else {
                base.units() * 100
            }
        } else {
            let card = if source == "customer" {
                tariff
            } else {
                let card = super::Tariff::from_receipt(
                    &self.tariff,
                    self.account_catalog_version.as_deref(),
                )
                .context("unknown upstream account catalog version")?;
                ensure!(
                    card.priced(&self.model),
                    "upstream account catalog model mismatch"
                );
                card
            };
            let (i, o, r, w) = tokens.parts(card, self.responses_service_tier);
            i + o + r + w
        };
        ensure!(
            (0..10i128.pow(20)).contains(&raw),
            "account price exceeds precision"
        );
        Ok((raw > 0).then(|| BigDecimal::new(raw.into(), 10)))
    }
}

async fn charge_wallet(
    store: &Store,
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    c: &Charge,
    tariff: super::Tariff,
    account_base: Option<i128>,
    cost: Amount,
) -> anyhow::Result<()> {
    let fields = serde_json::to_vec(&(
        &c.payload_tag,
        c.bedrock_upstream_model
            .as_deref()
            .or(c.vertex_upstream_model.as_deref())
            .unwrap_or(&c.model),
        &c.account_id,
        c.rate_e8,
        c.input_tokens,
        c.output_tokens,
        &c.base_cost,
        &c.actual_cost,
        c.meter_total,
        c.meter_windows,
    ))?;
    let fingerprint = if let Some(meter) = &c.voice_meter {
        crypto::digest(
            &store.1,
            b"grok-voice/metered/v1",
            &serde_json::to_vec(&(&fields, &c.voice_quote, meter))?,
        )
    } else if let Some(meter) = &c.video_meter {
        crypto::digest(
            &store.1,
            b"videos/metered/v1",
            &serde_json::to_vec(&(&fields, meter))?,
        )
    } else if let Some(endpoint) = &c.gemini_upstream {
        crypto::digest(
            &store.1,
            b"gemini/count/metered/v1",
            &serde_json::to_vec(&(
                &fields,
                endpoint,
                &c.chat_platform,
                c.cached_input,
                c.images.generated,
                &c.group_text_quote,
                &c.responses_catalog_quote,
            ))?,
        )
    } else if let Some(quote) = &c.image_quote {
        crypto::digest(
            &store.1,
            b"images/metered/v1",
            &serde_json::to_vec(&(
                &fields,
                quote,
                &c.image_output,
                c.generated_image_tokens,
                c.cached_input,
                &c.writes,
            ))?,
        )
    } else if let Some(quote) = &c.haiku_text_quote {
        crypto::digest(
            &store.1,
            b"messages/channel-quote/v1",
            &serde_json::to_vec(&(&fields, &c.cache, quote))?,
        )
    } else if c.haiku_cache_version == 1 {
        crypto::digest(
            &store.1,
            b"messages/cache-metered/v1",
            &serde_json::to_vec(&(&fields, &c.cache))?,
        )
    } else if tariff == super::Tariff::Messages {
        crypto::digest(&store.1, b"messages/metered/v1", &fields)
    } else if let Some(quote) = c
        .group_text_quote
        .as_ref()
        .or(c.responses_catalog_quote.as_ref())
    {
        crypto::digest(
            &store.1,
            b"responses/group-text/v1",
            &serde_json::to_vec(&(
                &fields,
                c.cached_input,
                &c.writes,
                &c.price_version,
                &c.billing_model,
                c.responses_service_tier,
                c.priority_at_standard,
                quote,
            ))?,
        )
    } else if c.writes.total > 0 {
        crypto::digest(
            &store.1,
            b"responses/cache-write/v1",
            &serde_json::to_vec(&(
                &fields,
                c.cached_input,
                &c.writes,
                &c.price_version,
                &c.billing_model,
                c.responses_service_tier,
                c.priority_at_standard,
            ))?,
        )
    } else if let Some(tier) = c.responses_service_tier {
        crypto::digest(
            &store.1,
            if c.priority_at_standard {
                b"responses/metered/v4"
            } else {
                b"responses/metered/v3"
            },
            &serde_json::to_vec(&(
                &fields,
                c.cached_input,
                &c.price_version,
                &c.billing_model,
                tier,
            ))?,
        )
    } else if c.price_version.is_some() || c.billing_model.is_some() {
        crypto::digest(
            &store.1,
            b"responses/metered/v2",
            &serde_json::to_vec(&(&fields, c.cached_input, &c.price_version, &c.billing_model))?,
        )
    } else {
        crypto::digest(
            &store.1,
            b"responses/metered/v1",
            &serde_json::to_vec(&(&fields, c.cached_input, &c.tariff))?,
        )
    };
    let fingerprint = if let Some(quote) = &c.responses_image_quote {
        crypto::digest(
            &store.1,
            b"responses/image/metered/v1",
            &serde_json::to_vec(&(
                fingerprint,
                quote,
                &c.image_output,
                c.generated_image_tokens,
            ))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if c.antigravity_image_output != 0 {
        crypto::digest(
            &store.1,
            b"messages/antigravity-images/v1",
            &serde_json::to_vec(&(fingerprint, c.antigravity_image_output))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if let Some(image) = &c.gemini_image_quote {
        crypto::digest(
            &store.1,
            if c.gemini_stream {
                b"gemini/stream/metered/v1"
            } else {
                b"gemini/generate/metered/v1"
            },
            &serde_json::to_vec(&(fingerprint, image, c.gemini_image_count))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if c.observed_service_tier.is_some() {
        crypto::digest(
            &store.1,
            b"responses/tier/v1",
            &serde_json::to_vec(&(
                fingerprint,
                c.observed_service_tier,
                c.settled_service_tier,
                &c.tier_price_quote,
            ))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if let Some(quote) = &c.response_price_quote {
        crypto::digest(
            &store.1,
            b"response/price/v1",
            &serde_json::to_vec(&(fingerprint, &c.response_model, quote))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if c.images.input > 0 {
        crypto::digest(
            &store.1,
            if tariff == super::Tariff::Embeddings {
                b"embeddings/image-input/v1"
            } else if c.chat_platform.is_none() {
                b"responses/image-input/v1"
            } else {
                b"grok/image-input/v1"
            },
            &serde_json::to_vec(&(fingerprint, c.images.input, c.images.cached))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if c.grok_search_count > 0 {
        crypto::digest(
            &store.1,
            b"grok/search/v1",
            &serde_json::to_vec(&(
                fingerprint,
                c.grok_search_count,
                &c.grok_search_price_per_1k,
            ))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if let Some(channel) = &c.channel_id {
        crypto::digest(
            &store.1,
            b"channel/billing/v1",
            &serde_json::to_vec(&(
                fingerprint,
                channel,
                &c.account_stats_source,
                &c.account_catalog_version,
                account_base,
                c.account_rate_e4,
            ))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if let Some(quote) = &c.account_stats_quote {
        crypto::digest(
            &store.1,
            b"channel/account-rule/v1",
            &serde_json::to_vec(&(fingerprint, quote))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if let Some(snapshot) = c
        .haiku_account_catalog_quote
        .as_ref()
        .or(c.responses_account_catalog_quote.as_ref())
    {
        crypto::digest(
            &store.1,
            if tariff == super::Tariff::Messages {
                b"messages/account-catalog/v1"
            } else {
                b"responses/account-catalog/v1"
            },
            &serde_json::to_vec(&(fingerprint, snapshot))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if let Some(mapped) = &c.channel_mapped_model {
        crypto::digest(
            &store.1,
            b"channel/mapped-model/v1",
            &serde_json::to_vec(&(fingerprint, mapped))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if let Some(platform) = c
        .chat_platform
        .as_deref()
        .or(c.antigravity_messages.then_some("antigravity"))
    {
        crypto::digest(
            &store.1,
            b"chat/platform/v1",
            &serde_json::to_vec(&(fingerprint, platform))?,
        )
    } else {
        fingerprint
    };
    let endpoint = c
        .responses_upstream
        .as_deref()
        .or_else(|| c.provider_messages.then_some("/v1/responses"));
    let fingerprint = if let Some(endpoint) = endpoint {
        crypto::digest(
            &store.1,
            if c.provider_messages {
                b"messages/provider/upstream/v1"
            } else {
                b"responses/upstream/v1"
            },
            &serde_json::to_vec(&(fingerprint, endpoint))?,
        )
    } else {
        fingerprint
    };
    let fingerprint = if let Some(rule) = &c.dynamic_rule {
        crypto::digest(
            &store.1,
            b"native/dynamic-rate/v1",
            &serde_json::to_vec(&(fingerprint, rule, cost.text()))?,
        )
    } else {
        fingerprint
    };
    let result = apply_usage_debit(
        tx,
        &UsageDebit {
            user_id: &c.user_id,
            key_id: &c.key_id,
            request_tag: c.request_tag.as_slice().try_into()?,
            fingerprint: fingerprint.as_slice().try_into()?,
            cost,
        },
    )
    .await?;
    ensure!(
        result == DebitOutcome::Applied,
        "wallet and usage receipt mismatch"
    );
    Ok(())
}

async fn charge_subscription(
    db: &mut SqliteConnection,
    receipt: &str,
    charge: &Charge,
    subscription: &str,
    cost: i128,
) -> anyhow::Result<bool> {
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let usage: Option<(String, String, String)> = sqlx::query_as(
        "SELECT s.daily_usage,s.weekly_usage,s.monthly_usage
        FROM user_subscriptions s JOIN groups g ON s.group_id=g.id
        WHERE s.id=? AND s.user_id=? AND s.group_id=? AND s.deleted_at IS NULL AND s.status='active'
        AND s.expires_at_us>? AND g.deleted_at IS NULL",
    )
    .bind(subscription)
    .bind(&charge.user_id)
    .bind(&charge.group_id)
    .bind(now)
    .fetch_optional(&mut *db)
    .await?;
    let Some((daily, weekly, monthly)) = usage else {
        return Ok(false);
    };
    let add = |raw: &str| -> anyhow::Result<String> {
        let old = crate::groups::point_units(raw, 10)
            .ok()
            .context("invalid subscription usage")?;
        let next = old + cost;
        ensure!(
            old >= 0 && next < 10_i128.pow(20),
            "subscription usage out of range"
        );
        Ok(crate::groups::point_number(next, 10).to_string())
    };
    sqlx::query("INSERT INTO subscription_usage_charges(receipt_id,subscription_id,actual_cost) VALUES(?,?,?)")
        .bind(receipt).bind(subscription).bind(&charge.actual_cost).execute(&mut *db).await?;
    let changed = sqlx::query("UPDATE user_subscriptions SET daily_usage=?,weekly_usage=?,monthly_usage=?,updated_at_us=? WHERE id=?")
        .bind(add(&daily)?).bind(add(&weekly)?).bind(add(&monthly)?).bind(now).bind(subscription).execute(db).await?;
    ensure!(
        changed.rows_affected() == 1,
        "subscription changed during settlement"
    );
    Ok(true)
}

pub(super) async fn settle(store: &Store, id: &str) -> anyhow::Result<()> {
    ensure!(
        settle_if_active(store, id).await?,
        "admitted subscription is no longer active"
    );
    Ok(())
}

// A revoked or expired subscription leaves a metered receipt for reconciliation.
async fn settle_if_active(store: &Store, id: &str) -> anyhow::Result<bool> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let mut c: Charge =
        sqlx::query_as("SELECT * FROM message_calls WHERE id=? AND state IN ('metered','settled')")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if c.state == "settled" {
        tx.commit().await?;
        return Ok(true);
    }
    let tariff = super::Tariff::from_receipt(&c.tariff, c.price_version.as_deref())
        .context("unknown metered tariff")?;
    if matches!(
        tariff,
        super::Tariff::Images | super::Tariff::Videos | super::Tariff::Audio
    ) || c.responses_image_quote.is_some() && c.image_output.is_some()
    {
        let (total, cost, account) = if tariff == super::Tariff::Audio {
            use super::grok_voice_billing::{Meter, Quote};
            let quote: Quote =
                serde_json::from_str(c.voice_quote.as_deref().context("missing voice price")?)?;
            let meter: Meter = serde_json::from_str(
                c.voice_meter
                    .as_deref()
                    .context("missing voice measurement")?,
            )?;
            quote
                .costs(&meter.quantity, c.rate_e8)
                .ok()
                .context("invalid voice cost")?
        } else if tariff == super::Tariff::Videos {
            let meter: super::images::video::Meter =
                serde_json::from_str(c.video_meter.as_deref().context("missing video meter")?)?;
            meter.costs(c.rate_e8).ok().context("invalid video cost")?
        } else {
            let quote: super::images::Quote = if let Some(raw) = &c.responses_image_quote {
                serde_json::from_str::<super::images::ResponsesImagePrice>(raw)?.quote
            } else {
                serde_json::from_str(c.image_quote.as_deref().context("missing Images quote")?)?
            };
            let meter: crate::image_request::output::MeteredImage =
                serde_json::from_str(c.image_output.as_deref().context("missing Images meter")?)?;
            let tokens = super::TextTokens {
                input: c.input_tokens.try_into()?,
                output: c.output_tokens.try_into()?,
                cached: c.cached_input.try_into()?,
                writes: c.writes,
                images: super::ImageTokens {
                    generated: if c.responses_image_quote.is_some() {
                        c.generated_image_tokens.try_into()?
                    } else {
                        0
                    },
                    input: meter.image_input_tokens,
                    cached: meter.image_cached_tokens,
                },
            };
            let costs = quote
                .costs(
                    &meter,
                    tokens,
                    c.generated_image_tokens.try_into()?,
                    c.rate_e8,
                )
                .ok()
                .context("invalid Images cost")?;
            ensure!(
                costs.details == meter.token_costs && costs.mode == meter.billing_mode,
                "Images cost detail differs from frozen quote"
            );
            (costs.base, costs.actual, costs.account)
        };
        ensure!(
            super::images::base_text(&total, c.subscription_id.is_some())
                .ok()
                .as_ref()
                == Some(&c.base_cost)
                && cost.text() == c.actual_cost,
            "media charge differs from frozen price"
        );
        use num_traits::Zero;
        let account_decimal = account.as_ref().unwrap_or(&total);
        let account_base = c
            .channel_id
            .as_ref()
            .filter(|_| {
                !matches!(tariff, super::Tariff::Videos | super::Tariff::Audio)
                    || account.is_some()
                    || c.account_stats_source.as_deref() == Some("customer")
            })
            .and_then(|_| (!account_decimal.is_zero()).then_some(account_decimal))
            .map(|n| {
                super::tariff::account_stats::units_e10(n).context("invalid media account cost")
            })
            .transpose()?;
        let mut final_rate = None;
        let mut actual_cost = cost;
        if let Some(rule) = &c.dynamic_rule {
            let standard = super::tariff::group::amount(total.clone())
                .ok()
                .context("invalid media standard cost")?;
            if standard.units() > 0 {
                let account = super::tariff::group::amount(
                    account_decimal * BigDecimal::new(c.account_rate_e4.into(), 4),
                )
                .ok()
                .context("invalid dynamic media account cost")?;
                let (actual, rate) = dynamic::settle(&mut tx, &c, rule, standard, account).await?;
                actual_cost = actual;
                c.actual_cost = actual.text();
                final_rate = Some(rate);
            }
        }
        return commit_charge(
            store,
            tx,
            id,
            c,
            tariff,
            actual_cost,
            account_base,
            final_rate,
            total,
        )
        .await;
    }
    if matches!(
        tariff,
        super::Tariff::AlphaSearch { .. } | super::Tariff::GrokSearch { .. }
    ) {
        ensure!(
            c.input_tokens == 0
                && c.output_tokens == 0
                && c.cached_input == 0
                && c.writes.total == 0
                && c.images.input == 0
                && c.images.cached == 0
                && c.grok_search_count
                    == i64::from(matches!(tariff, super::Tariff::GrokSearch { .. }))
                && c.response_price_quote.is_none(),
            "unexpected token or tool meter on a standalone search"
        );
    }
    if tariff == super::Tariff::Embeddings {
        c.images.input = c
            .embedding_image_input
            .context("missing embedding input meter")?;
    }
    let tokens = super::TextTokens {
        images: c.images,
        input: c.input_tokens.try_into()?,
        output: c.output_tokens.try_into()?,
        cached: c.cached_input.try_into()?,
        writes: c.writes,
    };
    let baseline_quote = c
        .group_text_quote
        .as_deref()
        .or(c.haiku_text_quote.as_deref())
        .or(c.responses_catalog_quote.as_deref())
        .map(serde_json::from_str::<super::GroupTextQuote>)
        .transpose()?;
    let quote_tokens = if tariff == super::Tariff::Messages {
        let mut message = c.cache.text_tokens(tokens.input, tokens.output);
        message.images.generated = c.antigravity_image_output;
        message
    } else {
        tokens
    };
    let adopted = c
        .response_price_quote
        .as_deref()
        .map(serde_json::from_str::<super::GroupTextQuote>)
        .transpose()?;
    if let Some(q) = &adopted {
        ensure!(
            c.response_model_conflict == Some(false)
                && c.response_model.is_some()
                && baseline_quote
                    .as_ref()
                    .is_some_and(|baseline| baseline.permits_response_quote(q, quote_tokens)),
            "invalid adopted response price"
        );
    }
    let image = c
        .gemini_image_quote
        .as_deref()
        .map(serde_json::from_str::<super::images::GeminiImagePrice>)
        .transpose()?;
    ensure!(
        c.gemini_image_count == 0 || (image.is_some() && adopted.is_none()),
        "invalid Gemini image receipt"
    );
    let count = c.gemini_image_count.try_into()?;
    let image_quote = image.as_ref().and_then(|q| q.quote(count, c.input_tokens));
    let lowered = c
        .tier_price_quote
        .as_deref()
        .map(serde_json::from_str::<super::GroupTextQuote>)
        .transpose()?;
    if let Some(q) = &lowered {
        let original = adopted
            .as_ref()
            .or(baseline_quote.as_ref())
            .context("tier quote without baseline")?;
        ensure!(
            matches!(tariff, super::Tariff::Responses { .. })
                && c.settled_service_tier.is_some()
                && super::ServiceTier::cheaper(
                    c.responses_service_tier,
                    c.observed_service_tier,
                    false
                ) == c.settled_service_tier
                && original.permits_response_quote(q, quote_tokens)
                && q.base_decimal(quote_tokens) <= original.base_decimal(quote_tokens),
            "invalid tier price"
        );
    }
    let quote = image_quote
        .as_ref()
        .or(lowered.as_ref())
        .or(adopted.as_ref())
        .or(baseline_quote.as_ref());
    ensure!(
        c.grok_search_count == 0 || (c.chat_platform.as_deref() == Some("grok") && quote.is_some()),
        "invalid Grok search receipt"
    );
    let search =
        super::grok_search::surcharge(c.grok_search_price_per_1k.as_deref(), c.grok_search_count)
            .ok()
            .context("invalid frozen Grok search price")?;
    let (base, cost) = if let Some(q) = quote {
        q.cost_with_search(quote_tokens, c.rate_e8, c.priority_at_standard, &search)
    } else if c.haiku_cache_version == 1 {
        c.cache.cost(
            c.input_tokens.try_into()?,
            c.output_tokens.try_into()?,
            c.rate_e8,
        )
    } else {
        tokens.cost(
            tariff,
            c.rate_e8,
            c.responses_service_tier,
            c.priority_at_standard,
        )
    }
    .ok()
    .context("invalid v1 metered cost")?;
    let metered_model = if c.response_model_conflict.is_some() {
        &c.metered_response_model
    } else {
        &c.response_model
    };
    // Only legacy Haiku 4.5 receipts can use the unversioned flat tariff.
    if tariff == super::Tariff::Messages
        && let Some(model) = super::messages::WireModel::parse(&c.model)
        && model != super::messages::WireModel::HAIKU_45
    {
        let limits = model.limits();
        ensure!(
            c.haiku_text_quote.is_some()
                && c.haiku_cache_version == 1
                && (c.account_stats_source.as_deref() != Some("catalog")
                    || c.haiku_account_catalog_quote.is_some())
                && limits.contains(quote_tokens.full_input(), quote_tokens.output)
                && metered_model
                    .as_deref()
                    .is_none_or(|name| super::messages::WireModel::parse(name) == Some(model)),
            "invalid native Messages receipt"
        );
    }
    if c.subscription_id.is_some() {
        let units = quote
            .context("missing subscription quote")?
            .base_e10(quote_tokens, &search)
            .ok()
            .context("invalid subscription base cost")?;
        ensure!(
            crate::usage_cost_e10(&c.base_cost) == Some(units),
            "subscription base differs from frozen quote"
        );
    } else {
        ensure!(
            base.text() == c.base_cost,
            "wallet base differs from frozen quote"
        );
    }
    ensure!(
        cost.text() == c.actual_cost,
        "charge differs from frozen quote"
    );
    let (main_input, main_output) =
        if c.chat_platform.as_deref() == Some("grok") && super::grok_composer::model(&c.model) {
            super::grok_composer::main_counts(&mut tx, id, tokens).await?
        } else {
            (tokens.full_input(), tokens.output)
        };
    ensure!(
        (tariff.priced(c.billing_model.as_deref().unwrap_or(&c.model))
            || (c.web_search_emulated
                && tariff == super::Tariff::Messages
                && main_input == 0
                && main_output == 0
                && c.haiku_text_quote.is_some()))
            && (c.group_text_quote.is_none()
                && c.responses_catalog_quote.is_none()
                && c.price_version.is_none()
                && c.billing_model.is_none()
                && c.writes.total == 0
                || (if matches!(
                    tariff,
                    super::Tariff::GrokSearch { .. }
                        | super::Tariff::GeminiNative
                        | super::Tariff::ProviderText
                        | super::Tariff::Embeddings
                        | super::Tariff::AlphaSearch { .. }
                ) {
                    Some(tariff)
                } else {
                    super::Tariff::responses(&c.model)
                })
                .and_then(super::Tariff::limits)
                .is_some_and(|limits| limits.contains(main_input, main_output)
                    && metered_model
                        .as_deref()
                        .is_none_or(|m| super::Tariff::response_matches(&c.model, m)))),
        "metered receipt does not match tariff v1"
    );
    let account_decimal = c.account_cost(quote_tokens, tariff, quote, base, &search)?;
    let account_base = account_decimal
        .as_ref()
        .map(|v| {
            super::tariff::account_stats::units_e10(v).context("account price exceeds precision")
        })
        .transpose()?;
    let mut cost = cost;
    let mut final_rate = None;
    if !c.gemini_simple
        && let Some(rule) = &c.dynamic_rule
    {
        let q = quote.context("missing dynamic rate quote")?;
        // Free Priority uses the Standard schedule for the customer's portion only.
        let (_, standard) = q
            .cost_with_search(quote_tokens, 100_000_000, c.priority_at_standard, &search)
            .ok()
            .context("invalid dynamic standard cost")?;
        if standard.units() > 0 {
            let account = account_decimal.unwrap_or_else(|| q.base_decimal(quote_tokens) + &search)
                * BigDecimal::new(c.account_rate_e4.into(), 4);
            let account = super::tariff::group::amount(account)
                .ok()
                .context("dynamic account usage exceeds precision")?;
            let (actual, rate) = dynamic::settle(&mut tx, &c, rule, standard, account).await?;
            cost = actual;
            c.actual_cost = actual.text();
            final_rate = Some(rate);
        }
    }
    let total = if let Some(q) = quote {
        q.base_decimal(quote_tokens) + &search
    } else if tariff == super::Tariff::Messages {
        BigDecimal::new(base.units().into(), 8)
    } else {
        let (i, o, r, w) = tokens.parts(tariff, c.responses_service_tier);
        BigDecimal::new((i + o + r + w).into(), 10)
    };
    commit_charge(
        store,
        tx,
        id,
        c,
        tariff,
        cost,
        account_base,
        final_rate,
        total,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn commit_charge(
    store: &Store,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
    c: Charge,
    tariff: super::Tariff,
    cost: Amount,
    account_base: Option<i128>,
    final_rate: Option<i64>,
    total: BigDecimal,
) -> anyhow::Result<bool> {
    if c.gemini_simple
        || c.media_simple
        || c.voice_simple
        || c.messages_simple
        || c.ws_simple
        || c.responses_simple
        || c.chat_simple
        || c.embeddings_simple
        || c.alpha_search_simple
        || c.grok_search_simple
    {
        if cost > Amount::default() && c.meter_windows {
            key_effects(&mut tx, &c, cost.units()).await?;
        }
    } else if cost > Amount::default() {
        if let Some(subscription) = &c.subscription_id {
            if !charge_subscription(&mut tx, id, &c, subscription, cost.units() * 100).await? {
                tx.rollback().await?;
                return Ok(false);
            }
        } else {
            charge_wallet(store, &mut tx, &c, tariff, account_base, cost).await?;
        }
        key_effects(&mut tx, &c, cost.units()).await?;
        if c.subscription_id.is_none() {
            let provider = c
                .search_quota_platform
                .as_deref()
                .or(c.fingerprint_platform.as_deref())
                .or(c.chat_platform.as_deref())
                .or(c.antigravity_messages.then_some("antigravity"))
                .unwrap_or(match tariff {
                    super::Tariff::Messages => "anthropic",
                    _ => "openai",
                });
            if let Some(platform) = super::platform_quota::target(c.group_id.as_deref(), provider) {
                super::platform_quota::increment(
                    &mut tx,
                    &c.user_id,
                    platform,
                    &c.actual_cost,
                    DateTime::<Utc>::from(std::time::SystemTime::now()),
                    c.timezone.parse()?,
                )
                .await?;
            }
        }
    }
    if c.meter_account {
        // Upstream account quotas use TotalCost. A channel's independent account
        // statistics price is only used for reporting and dynamic-rule usage.
        let quota =
            super::tariff::group::amount(total * BigDecimal::new(c.account_rate_e4.into(), 4))
                .ok()
                .context("account quota cost exceeds precision")?;
        crate::accounts::quota::charge(
            &mut tx,
            store,
            &c.account_id,
            quota,
            std::time::SystemTime::now().into(),
        )
        .await?;
    }
    sqlx::query("INSERT INTO usage_cost_events(id,user_id,at_us,actual_cost) VALUES(?,?,?,?)")
        .bind(id)
        .bind(&c.user_id)
        .bind(c.measured_us)
        .bind(&c.actual_cost)
        .execute(&mut *tx)
        .await?;
    let changed =
        sqlx::query("UPDATE message_calls SET state='settled',actual_cost=?,final_rate_e4=?,account_stats_cost=? WHERE id=? AND state='metered'")
            .bind(&c.actual_cost).bind(final_rate)
            .bind(account_base.map(|v| crate::groups::point_number(v,10).to_string()))
            .bind(id)
            .execute(&mut *tx)
            .await?;
    ensure!(changed.rows_affected() == 1, "message receipt changed");
    super::billing_keys::record_settled(store, &mut tx, id).await?;
    let reopened =
        c.group_id.is_some() && Store::reopen_group_usage_day(&mut tx, c.measured_us).await?;
    tx.commit().await?;
    if reopened {
        store.8.group_usage_wake.notify_one();
    }
    Ok(true)
}

/// Called before serving. Only finish already measured local events. A sending
/// row with no trusted counters cannot be priced, released or retried here.
pub async fn recover_message_charges(store: &Store) -> anyhow::Result<()> {
    super::billing_keys::backfill(store).await?;
    let mut cursor: Option<(i64, String)> = None;
    loop {
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT measured_us,id FROM message_calls WHERE state='metered'
             AND (?1 IS NULL OR (measured_us,id)>(?1,?2)) ORDER BY measured_us,id LIMIT 64",
        )
        .bind(cursor.as_ref().map(|(at, _)| *at))
        .bind(cursor.as_ref().map(|(_, id)| id))
        .fetch_all(&store.0)
        .await?;
        if rows.is_empty() {
            return Ok(());
        }
        for (at, id) in rows {
            match settle_if_active(store, &id).await {
                Ok(true) => {}
                Ok(false) => eprintln!("Subscription charge awaiting reconciliation: {id}"),
                Err(e) if e.is::<super::billing_keys::RecordedCharge>() => {
                    store.log_warning(
                        "usage.billing",
                        "Conflicting billing identity awaiting reconciliation",
                    );
                }
                Err(e) => return Err(e),
            }
            cursor = Some((at, id));
        }
    }
}

#[derive(FromRow)]
struct Key {
    policy: String,
    status: String,
    quota_used: String,
    usage_5h: String,
    usage_1d: String,
    usage_7d: String,
    window_5h_us: Option<i64>,
    window_1d_us: Option<i64>,
    window_7d_us: Option<i64>,
}
async fn key_effects(db: &mut SqliteConnection, c: &Charge, delta: i128) -> anyhow::Result<()> {
    if !c.meter_total && !c.meter_windows {
        return Ok(());
    }
    let Some(mut k) = sqlx::query_as::<_, Key>(
        "SELECT * FROM personal_keys WHERE id=? AND user_id=? AND deleted_at IS NULL",
    )
    .bind(&c.key_id)
    .bind(&c.user_id)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(());
    };
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    if c.meter_total {
        let policy: Policy = serde_json::from_str(&k.policy)?;
        let cap = super::usage::limit(policy.quota.as_ref())
            .ok()
            .context("invalid stored key quota")?;
        let old = key_limit_units(&k.quota_used).context("invalid stored key meter")?;
        let next = old + delta;
        k.quota_used = Amount::from_units(next)
            .context("key meter overflow")?
            .text();
        if k.status == "active" && cap > 0 && old < cap && next >= cap {
            k.status = "quota_exhausted".into();
        }
    }
    if c.meter_windows {
        let zone = c.timezone.parse::<Tz>()?;
        (k.window_5h_us, k.usage_5h) = window(k.window_5h_us, &k.usage_5h, 5, now, zone, delta)?;
        (k.window_1d_us, k.usage_1d) = window(k.window_1d_us, &k.usage_1d, 24, now, zone, delta)?;
        (k.window_7d_us, k.usage_7d) = window(k.window_7d_us, &k.usage_7d, 168, now, zone, delta)?;
    }
    let changed=sqlx::query("UPDATE personal_keys SET status=?,quota_used=?,usage_5h=?,usage_1d=?,usage_7d=?,window_5h_us=?,window_1d_us=?,window_7d_us=?,updated_at=? WHERE id=? AND user_id=? AND deleted_at IS NULL")
        .bind(k.status).bind(k.quota_used).bind(k.usage_5h).bind(k.usage_1d).bind(k.usage_7d).bind(k.window_5h_us).bind(k.window_1d_us).bind(k.window_7d_us).bind(now.to_rfc3339()).bind(&c.key_id).bind(&c.user_id).execute(db).await?;
    ensure!(
        changed.rows_affected() == 1,
        "key changed during settlement"
    );
    Ok(())
}

fn window(
    start: Option<i64>,
    used: &str,
    hours: i64,
    now: DateTime<Utc>,
    zone: Tz,
    delta: i128,
) -> anyhow::Result<(Option<i64>, String)> {
    let at = now.timestamp_micros();
    let expired = if let Some(start) = start {
        let end = if hours == 168 {
            let local = DateTime::from_timestamp_micros(start)
                .context("invalid window time")?
                .with_timezone(&zone)
                .naive_local();
            local
                .checked_add_days(Days::new(7))
                .and_then(|v| postgres_wall(v, zone))
        } else {
            start.checked_add(hours * 3_600_000_000)
        }
        .context("invalid window end")?;
        end <= at
    } else {
        false
    };
    let start = if expired || start.is_none() {
        Some(if hours == 5 {
            at
        } else {
            postgres_wall(
                now.with_timezone(&zone)
                    .date_naive()
                    .and_hms_opt(0, 0, 0)
                    .context("invalid local midnight")?,
                zone,
            )
            .context("invalid local midnight")?
        })
    } else {
        start
    };
    let next = delta
        + if expired {
            0
        } else {
            key_limit_units(used).context("invalid key window")?
        };
    Ok((
        start,
        Amount::from_units(next)
            .context("key window overflow")?
            .text(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn null_start_preserves_use_and_calendar_week_spans_fall_back() {
        let zone = chrono_tz::America::New_York;
        let start = DateTime::parse_from_rfc3339("2026-10-29T00:00:00-04:00")
            .unwrap()
            .timestamp_micros();
        let end = DateTime::parse_from_rfc3339("2026-11-05T00:00:00-05:00")
            .unwrap()
            .to_utc();
        let before = end - chrono::Duration::minutes(1);
        assert_eq!(
            window(Some(start), "1", 168, before, zone, 1).unwrap(),
            (Some(start), "1.00000001".into())
        );
        assert_eq!(
            window(Some(start), "1", 168, end, zone, 1).unwrap(),
            (Some(end.timestamp_micros()), "0.00000001".into())
        );
        assert_eq!(
            window(None, "1", 24, end, zone, 1).unwrap(),
            (Some(end.timestamp_micros()), "1.00000001".into())
        );
    }
}
