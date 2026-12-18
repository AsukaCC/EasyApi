use super::*;
use crate::accounts::{openai_ws, scheduling_threshold};
use crate::{
    groups,
    model_channels::{self, BillingSource},
    personal_keys::crypto,
};
use serde_json::Value;

pub(super) struct Route {
    pub provider: &'static str,
    model: String,
    exact_owner: bool,
    forwarded: bool,
}

pub(super) async fn route(
    _g: &Gateway,
    auth: &mut usage::Authorized,
    request: &ImageRequest,
) -> Result<Route> {
    let group = auth.row.group_id.as_deref();
    let platform = auth.row.group_platform.as_deref();
    let forwarded = auth.row.forwarded_model(&request.model)?;
    let model = forwarded.as_deref().unwrap_or(&request.model);
    let wrong_platform = if request.video.is_some() {
        super::video::unsupported
    } else {
        platform_error
    };
    let (routed, owner, provider) = match (platform, group) {
        (Some("openai"), _) => (model.to_owned(), false, "openai"),
        _ => return Err(wrong_platform()),
    };
    if request.video.is_some() && provider != "grok" {
        return Err(wrong_platform());
    }
    if request.grok != (provider == "grok") {
        return Err(unavailable());
    }
    let routed = if request.video.is_some() {
        routed
    } else if request.grok {
        crate::image_request::grok::model(&routed).to_owned()
    } else {
        request.capability(&routed).map_err(invalid)?;
        routed
    };
    if !auth.row.allows_images {
        return Err(super::super::responses_ws::image_intent::denied());
    }
    Ok(Route {
        provider,
        model: routed,
        exact_owner: owner,
        forwarded: forwarded.is_some(),
    })
}

pub(super) async fn select(
    g: &Gateway,
    auth: &mut usage::Authorized,
    call: &Call,
    route: Route,
    excluded: &[String],
    retry_account: Option<&str>,
    held_slot: Option<&str>,
) -> Result<(openai_ws::Account, String, ranked::Candidate)> {
    let request = &call.request;
    let primary = auth.row.group_id.clone();
    let group = primary.as_deref();
    let Route {
        provider,
        model: routed,
        exact_owner: owner,
        forwarded,
    } = route;
    let config: Value = serde_json::from_str(auth.row.group_config.as_deref().unwrap_or("{}"))?;
    if !request.grok
        && (config["claude_code_only"] == true || auth.row.dispatch_tiers(false, true)?.is_none())
    {
        return Err(unavailable());
    }
    let policy = model_channels::routing(&mut auth.tx, group).await?;
    if policy.restricted(provider, &routed) {
        return Err(Error::model_not_found(&request.model));
    }
    let mapped = if request.grok {
        routed.as_str()
    } else {
        let mapped = policy.mapped(provider, &routed).unwrap_or(&routed);
        request.capability(mapped).map_err(invalid)?;
        mapped
    };
    for candidate in ranked::candidates_at(auth, provider, auth.now, &request.model).await? {
        if !request.grok
            && (candidate.config["claude_code_only"] == true
                || usage::Record::tiers_from_config(
                    candidate.admin_config.as_deref(),
                    false,
                    true,
                )?
                .is_none())
        {
            continue;
        }
        let secondary;
        let candidate_channel = if group == Some(candidate.id.as_str()) {
            &policy
        } else {
            secondary = model_channels::routing(&mut auth.tx, Some(&candidate.id)).await?;
            &secondary
        };
        if candidate_channel.restricted(provider, &routed) {
            continue;
        }
        let pool = crate::accounts::scheduling_pool::Pool::for_mode(
            Some(&candidate.id),
            g.store.8.simple_mode,
        );
        scheduling_threshold::apply_to_pool(&mut auth.tx, &g.store, &pool, provider, auth.now)
            .await
            .map_err(|_| Error::storage())?;
        let session = call.session.as_ref().filter(|_| provider == "openai");
        let preference = match session {
            Some(s) => {
                s.preference(auth, &candidate.id, g.store.8.simple_mode, excluded)
                    .await?
            }
            None => None,
        };
        let (account, _) = openai_ws::select(
            &mut auth.tx,
            &g.store,
            &pool,
            openai_ws::Target {
                oauth_only: !request.grok && candidate.config["require_oauth_only"] == true,
                require_privacy: !request.grok && candidate.config["require_privacy_set"] == true,
                image: Some(openai_ws::MediaTarget::Generate(openai_ws::ImageTarget {
                    request,
                    retry_account,
                })),
                standalone: None,
                profit_gate: None,
                count_tokens: false,
                platform: provider,
                channel: candidate_channel,
                scheduling: (provider == "openai").then(|| openai_ws::Scheduling {
                    previous_account: None,
                    key_id: &auth.row.id,
                }),
                held_slot,
                session_preference: preference.as_ref(),
                connected_account: None,
                model: mapped,
                owner_alias: owner.then_some(routed.as_str()),
                http_selection_model: (mapped != routed).then_some(routed.as_str()),
                messages_default_model: None,
                channel_billing_model: None,
                require_forwarding: false,
                use_result_price: false,
                priced_model: None,
                group_forwarded: forwarded,
                chat: false,
                messages_ingress: false,
                responses_bridge: false,
                compact: false,
            },
            openai_ws::Transport::Http(g.ws.config.http_origin(), excluded),
            &g.ws.transient,
        )
        .await?;
        if let Some(account) = account {
            return Ok((account, mapped.to_owned(), candidate));
        }
    }
    if !request.grok && retry_account.is_none() && excluded.is_empty() {
        let pool = crate::accounts::scheduling_pool::Pool::for_mode(group, g.store.8.simple_mode);
        let alias = owner.then_some(routed.as_str());
        if let Some(tier) = crate::accounts::availability::unsupported_image_tier(
            &mut auth.tx,
            &g.store.1,
            &pool,
            &routed,
            &request.size,
            alias,
        )
        .await
        {
            return Err(invalid(&format!(
                "Image size {:?} ({tier} tier) is not supported by any account in this group",
                request.size.trim()
            )));
        }
        let diagnosis = crate::accounts::availability::diagnose(
            &mut auth.tx,
            &g.store.1,
            &pool,
            provider,
            &routed,
            alias,
        )
        .await;
        if diagnosis.unsupported {
            return Err(Error::model_not_found(&request.model));
        }
        if !request.grok {
            return Err(unavailable().with_cooldown(&diagnosis, g));
        }
    }
    Err(if request.grok {
        grok_unavailable()
    } else {
        unavailable()
    })
}

pub(super) struct Receipt {
    pub id: String,
    pub quote: Quote,
    pub rate: i64,
    pub sub: bool,
    pub count_billing: bool,
}

pub(super) struct SourceReceipt {
    pub trace: Option<String>,
    pub endpoint: Option<&'static str>,
}

pub(super) async fn reserve(
    g: &Gateway,
    auth: &mut usage::Authorized,
    call: &Call,
    account: &openai_ws::Account,
    mapped: &str,
    candidate: ranked::Candidate,
) -> Result<Receipt> {
    let req = &call.request;
    let identity = call.identity.as_deref();
    let payload_tag = &call.digest;
    let group = Some(candidate.id.as_str());
    let config = candidate.config;
    let tiers: usage::GroupTiers = serde_json::from_str(
        candidate
            .admin_config
            .as_deref()
            .ok_or_else(Error::storage)?,
    )?;
    let channel = model_channels::billing_channel(&mut auth.tx, group).await?;
    let bill = match channel.as_ref().map(|c| c.source) {
        _ if req.grok => mapped,
        Some(BillingSource::Requested) => req.model.as_str(),
        Some(BillingSource::ChannelMapped) if mapped != req.model => mapped,
        _ => &account.model,
    };
    let catalog = messages::Claim::catalog(&g.store, None);
    let rule = groups::matched_price(tiers.model_pricing.as_deref().unwrap_or_default(), bill);
    let at = auth.now.timestamp();
    let model = super::super::tariff::group::TextModel {
        name: bill,
        tariff: super::super::Tariff::Images,
        declared: true,
        image_rates: true,
        anthropic_ttl: false,
        long_context: config["long_context_pricing_enabled"] != false
            && account.long_context_billing,
        catalog: &catalog,
    };
    let customer = Schedule::resolve(
        model,
        at,
        &config,
        rule,
        channel
            .as_ref()
            .and_then(|c| c.price(account.platform, bill)),
        ImagePricing::Endpoint,
    )?;
    let custom_stats = channel
        .as_ref()
        .and_then(|c| c.account_price(&account.id, group, &account.model))
        .map(|r| {
            super::super::tariff::account_stats::StatsQuote::resolve(
                r,
                model.tariff,
                false,
                &account.model,
                u32::MAX.into(),
                None,
                false,
            )
        })
        .transpose()?;
    let account_model = super::super::tariff::group::TextModel {
        name: &account.model,
        long_context: true,
        ..model
    };
    let catalog_stats = if channel.as_ref().is_some_and(|c| !c.use_customer_cost)
        && catalog.lookup_at(&account.model, Some(at)).is_some()
    {
        Some(account_model.catalog_quote(None, at, None)?)
    } else {
        None
    };
    let quote = Quote {
        customer,
        account: None,
        custom_stats,
        catalog_stats,
    };
    let rate = candidate.plan.base_e8;
    let discount = candidate.plan.eligible.select(&account.model).cloned();
    let tier = Tier::classify(&req.size).unwrap_or(Tier::Two);
    let simple = g.store.8.simple_mode;
    let estimate = if simple {
        crate::wallet::Amount::default()
    } else {
        quote.estimate(tier, req.count, rate)?
    };
    let id = uuid::Uuid::now_v7().to_string();
    let tag = crypto::digest(
        &g.store.1,
        b"images/id/v1",
        identity.unwrap_or(&id).as_bytes(),
    );
    let db = &mut *auth.tx;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM message_calls WHERE key_id=? AND
         (request_tag=? OR (? AND explicit_id=0 AND payload_tag=? AND state<>'settled')))",
    )
    .bind(&auth.row.id)
    .bind(&tag)
    .bind(identity.is_none())
    .bind(payload_tag)
    .fetch_one(&mut *db)
    .await?;
    if exists
        || super::super::billing_keys::recorded(
            db,
            &auth.row.id,
            &super::super::billing_keys::generated_tag(&g.store, &id, None),
        )
        .await?
    {
        return Err(Error::new(
            409,
            "conflict_error",
            "Image request already admitted",
        ));
    }
    let (slots, account_rate): (i64, i64) = sqlx::query_as(
        "SELECT concurrency,rate_units FROM upstream_account_data WHERE account_id=?",
    )
    .bind(&account.id)
    .fetch_one(&mut *db)
    .await?;
    let subscription = candidate.subscription_id.filter(|_| !simple);
    let sub = subscription.is_some();
    messages::check_capacity(
        db,
        &auth.row.user_id,
        &account.id,
        slots,
        (!simple && !sub).then_some(estimate),
    )
    .await?;
    let total = usage::limit(auth.policy.quota.as_ref())? > 0;
    let windows = [
        &auth.policy.rate_limit_5h,
        &auth.policy.rate_limit_1d,
        &auth.policy.rate_limit_7d,
    ]
    .into_iter()
    .map(|n| usage::limit(n.as_ref()))
    .collect::<Result<Vec<_>>>()?
    .into_iter()
    .any(|n| n > 0);
    let source = channel.as_ref().map(|c| {
        if c.use_customer_cost {
            "customer"
        } else {
            "catalog"
        }
    });
    let mapped_model = channel
        .as_ref()
        .and_then(|_| (mapped != req.model).then_some(mapped));
    sqlx::query(
        "INSERT INTO message_calls(
           ip_address,id,user_id,key_id,account_id,group_id,request_tag,payload_tag,explicit_id,
           model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,
           state,requested_model,tariff,price_version,responses_http_stream,subscription_id,
           meter_account,image_endpoint,image_quote,channel_id,account_stats_source,channel_mapped_model,dynamic_rule,chat_platform,media_simple)
         VALUES(?, ?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,'sending',?,'responses-mini-v1','images-v2',?,?,?,?,?,?,?,?,?,?,?)"
    )
    .bind(auth.client_ip.map(|ip| ip.to_string()))
    .bind(&id)
    .bind(&auth.row.user_id)
    .bind(&auth.row.id)
    .bind(&account.id)
    .bind(group)
    .bind(tag)
    .bind(payload_tag)
    .bind(identity.is_some())
    .bind(&account.model)
    .bind(rate)
    .bind(account_rate)
    .bind(!simple && total)
    .bind(windows && (!simple || g.store.8.simple_mode_key_rate_limit_enabled))
    .bind(g.zone.name())
    .bind(estimate.text())
    .bind(auth.now.timestamp_micros())
    .bind(&req.model)
    .bind(req.stream)
    .bind(subscription)
    .bind(!simple && account.meter_quota)
    .bind(req.endpoint.path())
    .bind(serde_json::to_string(&quote)?)
    .bind(channel.as_ref().map(|c| &c.id))
    .bind(source)
    .bind(mapped_model)
    .bind(discount.filter(|_| !simple).as_ref().map(serde_json::to_string).transpose()?)
    .bind(req.grok.then_some(account.platform))
    .bind(simple)
    .execute(&mut *db)
    .await?;
    sqlx::query("UPDATE upstream_account_data SET last_used_us=? WHERE account_id=?")
        .bind(auth.now.timestamp_micros())
        .bind(&account.id)
        .execute(db)
        .await?;
    Ok(Receipt {
        id,
        quote,
        rate,
        sub,
        count_billing: config["image_count_billing"] == true,
    })
}

impl Receipt {
    pub(super) async fn discard(&self, g: &Gateway) -> Result<()> {
        self.discard_on(&mut *g.store.0.acquire().await?).await
    }
    pub(super) async fn discard_on(&self, db: &mut sqlx::SqliteConnection) -> Result<()> {
        let removed=sqlx::query("DELETE FROM message_calls WHERE id=? AND state='sending' AND image_endpoint IS NOT NULL")
            .bind(&self.id).execute(db).await?.rows_affected();
        if removed != 1 {
            return Err(Error::storage());
        }
        Ok(())
    }
    pub(super) async fn measure(
        &self,
        g: &Gateway,
        out: ImageOutput,
        usage: (super::super::TextTokens, u32, u32),
        first_ms: Option<i64>,
        duration: i64,
        upstream: SourceReceipt,
    ) -> Result<()> {
        let (tokens, reported_input, generated) = usage;
        let mut evidence = crate::image_request::output::MeteredImage {
            output: out,
            upstream_endpoint: upstream.endpoint.map(str::to_owned),
            reported_input,
            image_input_tokens: tokens.images.input,
            image_cached_tokens: tokens.images.cached,
            token_costs: None,
            billing_mode: None,
        };
        let costs = self.quote.costs(&evidence, tokens, generated, self.rate)?;
        if costs.mode.as_deref() == Some("token") && costs.details.is_none() {
            g.store.log_warning(
                "service.openai_gateway",
                "openai_usage.pricing_missing_record_zero_cost",
            );
        }
        evidence.billing_mode = costs.mode;
        evidence.token_costs = costs.details;
        let changed = sqlx::query(
            "UPDATE message_calls SET state='metered',image_output=?,input_tokens=?,output_tokens=?,
             cached_input=?,responses_write=?,responses_write_30m=?,responses_write_12h=?,
             generated_image_tokens=?,base_cost=?,actual_cost=?,duration_ms=?,first_token_ms=?,measured_us=?,upstream_request_id=?
             WHERE id=? AND state='sending'"
        )
        .bind(serde_json::to_string(&evidence)?)
        .bind(i64::try_from(tokens.input).map_err(|_| Error::storage())?)
        .bind(i64::try_from(tokens.output).map_err(|_| Error::storage())?)
        .bind(i64::try_from(tokens.cached).map_err(|_| Error::storage())?)
        .bind(tokens.writes.total)
        .bind(tokens.writes.short)
        .bind(tokens.writes.long)
        .bind(generated)
        .bind(base_text(&costs.base,self.sub)?)
        .bind(costs.actual.text())
        .bind(duration)
        .bind(first_ms)
        .bind(chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros())
        .bind(upstream.trace)
        .bind(&self.id)
        .execute(&g.store.0)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(Error::storage());
        }
        super::super::settlement::settle(&g.store, &self.id)
            .await
            .map_err(|_| Error::storage())
    }
}
