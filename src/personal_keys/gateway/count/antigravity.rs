//! Antigravity account selection for the Anthropic Messages and count_tokens endpoints.
use super::super::{profit::UserPrice, ranked_groups};
use super::*;
use crate::accounts::dispatch::gemini;
use crate::accounts::profit_control::Gate;

pub(super) async fn count(
    g: &Gateway,
    client: &RequestKey,
    source: &str,
    target: Option<&routing::Target>,
    pricing: &mut MessagesPricing,
) -> Result<Response> {
    let mut count_request = true;
    let (account, model) = loop {
        let mut auth = client.authorize(g, true).await?;
        let model = resolve_model(g, &mut auth, source, target, false).await?;
        let checked =
            eligibility::before_selection_for_mode(g, auth, "antigravity", count_request).await?;
        count_request = false;
        let Some(mut auth) = checked else { continue };
        let result = AccountSelection {
            model: &model,
            target,
            messages: None,
            cli: false,
            held: None,
        }
        .select(g, &mut auth, pricing, None)
        .await;
        if result.as_ref().is_err_and(|e| e.1 == "INTERNAL_ERROR") {
            return Err(Error::storage());
        }
        auth.finish(g).await?;
        break (result?.account, model);
    };
    crate::settings::ops::system_logs::access::selected_route(
        &account.id,
        "antigravity",
        &model,
        None,
    );
    Err(Error::new(
        404,
        "not_found_error",
        "count_tokens endpoint is not supported for this platform",
    ))
}

pub(super) struct AccountRetry<'a> {
    pub previous_account: &'a str,
    pub excluded: &'a [String],
    pub claim: &'a super::super::messages::Claim,
    pub last_rejection: &'a mut Option<Error>,
    pub same_account_only: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn messages_plan(
    g: &Gateway,
    auth: &mut usage::Authorized,
    source: &str,
    target: Option<&routing::Target>,
    cli: bool,
    oauth_mode: Option<gemini::MessagesMode>,
    allow_refresh: bool,
    count_request: bool,
    pricing: &mut MessagesPricing,
    retry: Option<AccountRetry<'_>>,
    held: Option<&str>,
) -> Result<Selection> {
    let model = resolve_model(g, auth, source, target, true).await?;
    if let Some(commit) = Selection::check_billing(g, auth, "antigravity", count_request).await? {
        return Ok(commit);
    }
    let ingress_group = auth.row.group_id.clone();
    let forwarded = auth.row.forwarded_model(source)?;
    let Selected {
        account,
        channel_model,
        profit_gate,
        ranked_price,
        wire_model,
    } = AccountSelection {
        model: &model,
        target,
        cli,
        held,
        messages: Some(gemini::MessagesAccounts {
            oauth_mode,
            allow_refresh,
            oauth_only: false,
            require_privacy: false,
        }),
    }
    .select(g, auth, pricing, retry)
    .await?;
    if account.messages_refresh_due() {
        return if allow_refresh {
            Ok(Selection::Refresh(Box::new(account)))
        } else {
            Err(capacity())
        };
    }
    let route = account
        .messages_route(wire_model, oauth_mode, &g.store.8.url_allowlist)
        .ok_or_else(capacity)?;
    Ok(Selection::Ready(Box::new(Plan {
        ranked_price,
        ingress_group,
        route,
        forwarded,
        account_slot: None,
        channel_model,
        profit_gate,
    })))
}

async fn resolve_model(
    g: &Gateway,
    auth: &mut usage::Authorized,
    source: &str,
    target: Option<&routing::Target>,
    paid: bool,
) -> Result<String> {
    let model = match target {
        Some(expected) => {
            let route =
                routing::Route::for_key(&auth.row, if paid { "messages" } else { "count_tokens" })?
                    .ok_or_else(capacity)?;
            if route
                .resolve(
                    g,
                    &mut auth.tx,
                    source,
                    if paid { "messages" } else { "count_tokens" },
                    None,
                )
                .await?
                .as_ref()
                != Some(expected)
            {
                return Err(capacity());
            }
            expected.model.clone()
        }
        None => auth
            .row
            .forwarded_model(source)?
            .unwrap_or_else(|| source.to_owned()),
    };
    if dispatch::retired(source) || dispatch::retired(&model) {
        return Err(invalid(
            "GPT-5.4 and GPT-5.5 model families have been retired",
        ));
    }
    Ok(model)
}

struct Selected {
    account: gemini::Account,
    wire_model: String,
    channel_model: Option<String>,
    profit_gate: Option<Gate>,
    ranked_price: Option<UserPrice>,
}

struct AccountSelection<'a> {
    model: &'a str,
    target: Option<&'a routing::Target>,
    messages: Option<gemini::MessagesAccounts>,
    cli: bool,
    held: Option<&'a str>,
}

impl AccountSelection<'_> {
    async fn select(
        self,
        g: &Gateway,
        auth: &mut usage::Authorized,
        pricing: &mut MessagesPricing,
        retry: Option<AccountRetry<'_>>,
    ) -> Result<Selected> {
        let bound = auth.row.bound_groups()?;
        let paid = self.messages.is_some();
        let primary = auth.row.group_id.clone();
        let primary_platform = auth
            .row
            .group_platform
            .clone()
            .unwrap_or_else(|| "antigravity".into());
        let primary_policy =
            crate::model_channels::routing(&mut auth.tx, primary.as_deref()).await?;
        let channel_model = match &retry {
            Some(r) => r.claim.channel_model.clone(),
            None if paid => primary_policy
                .mapped(&primary_platform, self.model)
                .map(str::to_owned),
            None => None,
        };
        let config: Value = serde_json::from_str(auth.row.group_config.as_deref().unwrap_or("{}"))?;
        let subscription_required =
            paid && g.store.8.simple_mode && auth.row.group_type.as_deref() == Some("subscription");
        let candidates = ranked_groups::messages(
            auth,
            paid && bound.len() > 1,
            subscription_required,
            pricing.at,
            &pricing.requested_model,
        )
        .await?;
        let mut excluded = pricing.vetoes.clone();
        if let Some(r) = &retry {
            excluded.extend_from_slice(r.excluded);
        }
        let credit_retry = retry.as_ref().filter(|r| r.same_account_only);
        let mut last = Error::new(503, "api_error", "No available accounts");
        for candidate in candidates {
            let id = candidate
                .as_ref()
                .map(|c| c.id.as_str())
                .or(primary.as_deref());
            let subscription = candidate
                .as_ref()
                .map_or(auth.subscription_id.as_deref(), |c| {
                    c.subscription_id
                        .as_deref()
                        .filter(|_| !g.store.8.simple_mode)
                });
            if credit_retry.is_some_and(|r| !r.claim.matches_billing(id, subscription)) {
                continue;
            }
            let billing_config = candidate.as_ref().map_or(&config, |c| &c.config);
            let billing_platform = candidate
                .as_ref()
                .map_or(primary_platform.as_str(), |c| c.platform.as_str());
            let admin = candidate
                .as_ref()
                .map_or(auth.row.group_admin_config.as_deref(), |c| {
                    c.admin_config.as_deref()
                });
            if paid
                && id.is_some()
                && !usage::Record::supports_messages_policy(
                    admin.ok_or_else(Error::storage)?,
                    true,
                )?
            {
                continue;
            }
            // The dedicated prefix forces the provider and skips Claude Code fallback resolution.
            let fallback = if paid
                && self.target.is_some()
                && let Some(id) = id
            {
                fallback::account_group(&mut auth.tx, id, billing_config, self.cli, true).await?
            } else {
                None
            };
            let scheduling_id = fallback.as_ref().map(|f| f.id.as_str()).or(id);
            let platform = fallback
                .as_ref()
                .map_or(billing_platform, |f| f.platform.as_str());
            let group_config = fallback.as_ref().map_or(billing_config, |f| &f.config);
            let scheduling_admin = fallback.as_ref().map(|f| f.admin.as_str()).or(admin);
            if paid && self.target.is_some() && platform != "antigravity" {
                continue;
            }
            let selection_model = self.model;
            let secondary_policy;
            let policy = if scheduling_id == primary.as_deref() {
                &primary_policy
            } else {
                secondary_policy =
                    crate::model_channels::routing(&mut auth.tx, scheduling_id).await?;
                &secondary_policy
            };
            if policy.restricted(platform, selection_model) {
                last = Error::model_not_found(self.model);
                continue;
            }
            let price = candidate
                .as_ref()
                .map(|c| UserPrice::ranked(&auth.row.user_id, &c.id, &c.plan));
            let gate = match (scheduling_id, platform, scheduling_admin) {
                (Some(group), p @ ("anthropic" | "openai" | "grok"), Some(admin)) => match &price {
                    Some(price) => price.ranked_gate(&g.store, group, p, admin)?,
                    None => {
                        pricing
                            .account_gate(&g.store, &mut auth.tx, &auth.row, group, p, admin)
                            .await?
                    }
                },
                _ => None,
            };
            let groups = match (&fallback, &candidate) {
                (Some(f), _) => gemini::Groups::ConfiguredFallback(&f.id),
                (None, Some(c)) => gemini::Groups::Bound(std::slice::from_ref(&c.id)),
                (None, None) => gemini::Groups::Bound(&bound),
            };
            let wire_model = channel_model.as_deref().unwrap_or(self.model);
            let result = gemini::select_account(
                &g.store,
                &mut auth.tx,
                gemini::Selection {
                    platform: "antigravity",
                    messages: self.messages.map(|m| gemini::MessagesAccounts {
                        oauth_only: group_config["require_oauth_only"] == true
                            || billing_config["require_oauth_only"] == true,
                        require_privacy: group_config["require_privacy_set"] == true
                            || billing_config["require_privacy_set"] == true,
                        ..m
                    }),
                    user: &auth.row.user_id,
                    groups,
                    model: selection_model,
                    messages_channel_model: channel_model.as_deref(),
                    exact_alias: None,
                    generation_level: None,
                    channel: policy,
                    gate: gate.as_ref(),
                    excluded: &excluded,
                    preferred: retry.as_ref().map(|r| r.previous_account),
                    held: self.held,
                },
                credit_retry.map(|r| r.previous_account),
            )
            .await;
            match result {
                Ok(account) => {
                    if let Some(c) = candidate {
                        auth.select_billing_group(
                            g,
                            "antigravity",
                            c.id,
                            c.subscription_id.filter(|_| !g.store.8.simple_mode),
                        )
                        .await?;
                    }
                    return Ok(Selected {
                        account,
                        wire_model: wire_model.to_owned(),
                        channel_model,
                        profit_gate: gate,
                        ranked_price: price,
                    });
                }
                Err(Unavailable::Storage) => return Err(Error::storage()),
                Err(Unavailable::Channel | Unavailable::Model) => {
                    last = Error::model_not_found(self.model)
                }
                Err(Unavailable::Empty | Unavailable::Capacity) => {
                    last = Error::new(503, "api_error", "No available accounts")
                }
            }
        }
        Err(retry.and_then(|r| r.last_rejection.take()).unwrap_or(last))
    }
}
