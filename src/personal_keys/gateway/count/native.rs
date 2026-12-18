use super::super::{profit::UserPrice, ranked_groups};
use super::*;
use std::ops::ControlFlow;

#[derive(Clone, Copy)]
pub(super) struct Request<'a> {
    pub session_tag: Option<&'a [u8]>,
    pub effective: &'a str,
    pub forwarded: Option<&'a str>,
    pub source_config: Option<&'a Value>,
    pub paid: bool,
    pub allow_refresh: bool,
    pub cli: bool,
}

impl Request<'_> {
    pub(super) async fn schedule(
        self,
        g: &Gateway,
        auth: &mut usage::Authorized,
        pricing: &mut MessagesPricing,
        retry: Option<&mut RetrySelection<'_>>,
        ranked: bool,
    ) -> Result<Selection> {
        let Self {
            effective, paid, ..
        } = self;
        let request_model = effective;
        let ingress_group = auth.row.group_id.clone();
        let channel_model = if let Some(prior) = &retry {
            prior.claim.channel_model.clone()
        } else if paid {
            crate::model_channels::routing(&mut auth.tx, ingress_group.as_deref())
                .await?
                .mapped("anthropic", request_model)
                .map(str::to_owned)
        } else {
            None
        };
        let subscription_required =
            paid && g.store.8.simple_mode && auth.row.group_type.as_deref() == Some("subscription");
        let candidates = ranked_groups::messages(
            auth,
            ranked,
            subscription_required,
            pricing.at,
            &pricing.requested_model,
        )
        .await?;
        let mut last = capacity();
        for candidate in candidates {
            match self
                .select_group(
                    g,
                    auth,
                    pricing,
                    retry.as_deref(),
                    candidate,
                    channel_model.as_deref(),
                )
                .await?
            {
                ControlFlow::Continue(selected) => return Ok(selected),
                ControlFlow::Break(reason) => last = reason,
            }
        }
        Err(retry.and_then(|r| r.last_rejection.take()).unwrap_or(last))
    }

    async fn select_group(
        self,
        g: &Gateway,
        auth: &mut usage::Authorized,
        pricing: &mut MessagesPricing,
        retry: Option<&RetrySelection<'_>>,
        candidate: Option<ranked_groups::Candidate>,
        channel_model: Option<&str>,
    ) -> Result<ControlFlow<Error, Selection>> {
        let Self {
            effective,
            forwarded,
            session_tag,
            source_config,
            allow_refresh,
            paid,
            cli,
        } = self;
        let ingress_group = auth.row.group_id.clone();
        let ranked_price = candidate
            .as_ref()
            .map(|c| UserPrice::ranked(&auth.row.user_id, &c.id, &c.plan));
        let billing_group = candidate
            .as_ref()
            .map(|c| c.id.as_str())
            .or(ingress_group.as_deref());
        let platform = candidate
            .as_ref()
            .map(|c| c.platform.as_str())
            .or(auth.row.group_platform.as_deref())
            .unwrap_or_default();
        let admin = candidate
            .as_ref()
            .map_or(auth.row.group_admin_config.as_deref(), |c| {
                c.admin_config.as_deref()
            });
        let config = candidate.as_ref().map(|c| &c.config).or(source_config);
        if config.is_some_and(|cfg| {
            ["require_oauth_only", "require_privacy_set"]
                .iter()
                .any(|key| cfg.get(key).is_some_and(|v| !v.is_boolean()))
        }) {
            return Ok(ControlFlow::Break(capacity()));
        }
        if candidate.is_some()
            && !usage::Record::supports_messages_policy(admin.ok_or_else(Error::storage)?, paid)?
        {
            return Ok(ControlFlow::Break(capacity()));
        }
        let scheduling_override = match (billing_group, config) {
            (Some(group), Some(config)) => {
                fallback::account_group(&mut auth.tx, group, config, cli, paid).await?
            }
            _ => None,
        };
        if scheduling_override.as_ref().is_some_and(|group| {
            !matches!(group.platform.as_str(), "anthropic")
                || ["require_oauth_only", "require_privacy_set"]
                    .iter()
                    .any(|key| group.config.get(key).is_some_and(|v| !v.is_boolean()))
        }) {
            return Ok(ControlFlow::Break(capacity()));
        }
        let request_model = effective;
        let selection_model = effective;
        if candidate.is_some() && platform != "anthropic" {
            return Ok(ControlFlow::Break(capacity()));
        }
        let group = scheduling_override
            .as_ref()
            .map(|g| g.id.as_str())
            .or(billing_group);
        use crate::accounts::scheduling_pool::Pool;
        let pool = if paid {
            Pool::for_mode(group, g.store.8.simple_mode)
        } else {
            Pool::for_token_count(
                &mut auth.tx,
                &auth.row.bound_groups()?,
                group,
                &auth.row.user_id,
                g.store.8.simple_mode,
                auth.now.timestamp_micros(),
            )
            .await?
        };
        let profit_group = match &scheduling_override {
            Some(target) if target.platform == "anthropic" => {
                Some((target.id.as_str(), "anthropic", target.admin.as_str()))
            }
            None if matches!(platform, "anthropic" | "openai" | "grok") => {
                group.zip(admin).map(|(id, cfg)| (id, platform, cfg))
            }
            _ => None,
        };
        let profit_gate = match (profit_group, &ranked_price) {
            (Some((id, platform, admin)), Some(price)) => {
                price.ranked_gate(&g.store, id, platform, admin)?
            }
            (Some((id, platform, admin)), None) if paid => {
                pricing
                    .account_gate(&g.store, &mut auth.tx, &auth.row, id, platform, admin)
                    .await?
            }
            _ => None,
        };
        let policy = crate::model_channels::routing(&mut auth.tx, group).await?;
        let channel_error = async |auth: &mut usage::Authorized| {
            // The scheduler may use a fallback group. The handler diagnoses the
            // persistent pool of the caller's key and displays its request model.
            let missing = if g.store.8.simple_mode {
                crate::accounts::availability::unsupported_model_in_pool(
                    &mut auth.tx,
                    &g.store.1,
                    &Pool::for_mode(None, true),
                    "anthropic",
                    request_model,
                    None,
                )
                .await
            } else {
                crate::accounts::availability::unsupported_model(
                    &mut auth.tx,
                    &g.store.1,
                    auth.row.group_id.as_deref(),
                    "anthropic",
                    request_model,
                    None,
                )
                .await
            };
            if missing {
                Error::model_not_found(request_model)
            } else if paid {
                Error::new(
                    503,
                    "api_error",
                    &format!(
                        "No available accounts: no available accounts supporting model: {selection_model} (channel pricing restriction)"
                    ),
                )
            } else {
                capacity()
            }
        };
        if policy.restricted("anthropic", selection_model) {
            return Ok(ControlFlow::Break(channel_error(auth).await));
        }
        crate::accounts::scheduling_threshold::apply_to_pool(
            &mut auth.tx,
            &g.store,
            &pool,
            "anthropic",
            auth.now,
        )
        .await
        .map_err(|_| Error::storage())?;
        let mut excluded = retry
            .as_ref()
            .map_or_else(Vec::new, |r| r.excluded.to_vec());
        excluded.extend_from_slice(&pricing.vetoes);
        let route = dispatch::select(
            &mut auth.tx,
            &g.store.1,
            dispatch::Selection {
                zone: g.zone,
                session_tag,
                pool: &pool,
                channel: &policy,
                group,
                model: selection_model,
                request_model: channel_model.unwrap_or(request_model),
                excluded: &excluded,
                profit_gate: profit_gate.as_ref(),
                receipt: retry.as_ref().map(|r| r.claim.id.as_str()),
                exact_owner: false,
                allow_refresh,
                oauth_only: config.is_some_and(|cfg| cfg["require_oauth_only"] == true)
                    || scheduling_override
                        .as_ref()
                        .is_some_and(|group| group.config["require_oauth_only"] == true),
                paid,
                reset_after_us: (paid && g.store.8.prefer_soonest_reset)
                    .then(|| auth.now.timestamp_micros()),
            },
            g.dispatch.origin.as_deref(),
            &g.store.8.url_allowlist,
        )
        .await;
        let route = match route {
            Ok(dispatch::SelectedRoute::Ready(route)) => *route,
            Ok(dispatch::SelectedRoute::BedrockCountUnsupported { account_id }) => {
                crate::settings::ops::system_logs::access::selected_route(
                    &account_id,
                    "anthropic",
                    effective,
                    None,
                );
                return Err(Error::new(
                    404,
                    "not_found_error",
                    "count_tokens endpoint is not supported for Bedrock",
                ));
            }
            Ok(dispatch::SelectedRoute::Refresh(renewal)) => {
                return Ok(ControlFlow::Continue(Selection::RefreshAnthropic(renewal)));
            }
            Err(e) => {
                if !paid && g.store.8.simple_mode && !matches!(e, Unavailable::Storage) {
                    return Ok(ControlFlow::Break(channel_error(auth).await));
                }
                return Ok(ControlFlow::Break(match e {
                    Unavailable::Empty if paid => Error::new(
                        503,
                        "api_error",
                        "No available accounts: no available accounts",
                    ),
                    Unavailable::Empty | Unavailable::Capacity => capacity(),
                    Unavailable::Channel => channel_error(auth).await,
                    Unavailable::Storage => return Err(Error::storage()),
                    Unavailable::Model => Error::model_not_found(effective),
                }));
            }
        };
        if let Some(c) = candidate {
            auth.select_billing_group(
                g,
                "anthropic",
                c.id,
                c.subscription_id.filter(|_| !g.store.8.simple_mode),
            )
            .await?;
        }
        Ok(ControlFlow::Continue(Selection::Ready(Box::new(Plan {
            profit_gate,
            account_slot: None,
            route,
            forwarded: forwarded.map(str::to_owned),
            channel_model: channel_model.map(str::to_owned),
            ranked_price,
            ingress_group,
        }))))
    }
}
