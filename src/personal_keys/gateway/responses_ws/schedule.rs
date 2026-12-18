//! Keep the inbound mapping on the request while ranking eligible billing groups.
use super::*;
use crate::accounts::profit_control::Gate;
use crate::model_channels::{BillingChannel, BillingSource};
use crate::personal_keys::gateway::{profit::UserPrice, ranked_groups};
use std::sync::Arc;

pub(super) struct Group {
    pub id: String,
    pub subscription: Option<String>,
    pub price: UserPrice,
    pub gate: Option<Gate>,
}

pub(super) struct Scheduled {
    pub account: Option<Account>,
    pub compact_blocked: bool,
    pub pool: AccountPool,
    pub channel: Option<Arc<BillingChannel>>,
    pub group: Option<Group>,
}

pub(super) struct Request<'a> {
    pub requested_model: &'a str,
    pub credits: &'a mut scheduling_threshold::CreditPass,
    pub before_dial: Option<&'a Selection>,
    pub connected_group: Option<&'a str>,
    pub reuse_native_account: bool,
    pub openai_session: Option<&'a Session>,
    pub first_response: wire::FirstResponse<'a>,
    pub target: openai_ws::Target<'a>,
    pub transport: openai_ws::Transport<'a>,
    pub previous: Option<&'a messages::Claim>,
    pub pricing_at: chrono::DateTime<chrono::Utc>,
    pub paid: bool,
    pub ranked: bool,
    pub platform_wide_pool: bool,
}

impl Request<'_> {
    pub(super) async fn select(
        self,
        g: &Gateway,
        auth: &mut usage::Authorized,
        primary_pool: AccountPool,
    ) -> Result<ControlFlow<Scheduled, Restart>> {
        let platform = self.target.platform;
        let primary = auth.row.group_id.as_deref().map(str::to_owned);
        let mut groups: Vec<Option<ranked_groups::Candidate>> = if self.ranked {
            ranked_groups::candidates_at(auth, platform, self.pricing_at, self.requested_model)
                .await?
                .into_iter()
                .map(Some)
                .collect()
        } else {
            vec![None]
        };
        if let Some(group) = self
            .before_dial
            .and_then(|route| route.billing_group.as_deref())
            && let Some(index) = groups
                .iter()
                .position(|c| c.as_ref().is_some_and(|c| c.id == group))
        {
            groups[..=index].rotate_right(1);
        }
        let mut compact_blocked = false;
        for candidate in groups {
            let id = candidate
                .as_ref()
                .map(|c| c.id.as_str())
                .or(primary.as_deref());
            if self.connected_group.is_some() && self.connected_group != id {
                continue;
            }
            let pool = AccountPool::for_mode(id, self.platform_wide_pool);
            let preference = if platform == "openai"
                && let (Some(tag), Some(group)) = (self.openai_session, id)
            {
                tag.preference(
                    auth,
                    group,
                    self.platform_wide_pool,
                    self.transport.excluded(),
                )
                .await?
            } else {
                None
            };
            let secondary;
            let policy = if id == primary.as_deref() {
                self.target.channel
            } else {
                secondary = crate::model_channels::routing(&mut auth.tx, id).await?;
                &secondary
            };
            if self.ranked
                && !self.reuse_native_account
                && policy.restricted(
                    platform,
                    self.target
                        .http_selection_model
                        .unwrap_or(self.target.model),
                )
            {
                continue;
            }
            if platform == "openai"
                && let Some(batch) = self
                    .credits
                    .prepare(&mut auth.tx, &g.store, &pool, auth.now)
                    .await
                    .map_err(|_| Error::storage())?
            {
                return Ok(ControlFlow::Continue(Restart::Credits(batch)));
            }
            if matches!(
                platform,
                "openai" | "opencode_go" | "kimi" | "zhipu" | "minimax" | "grok"
            ) && scheduling_threshold::changes_due(
                &mut auth.tx,
                &g.store,
                &pool,
                platform,
                auth.now,
            )
            .await
            .map_err(|_| Error::storage())?
            {
                return Ok(ControlFlow::Continue(Restart::Threshold(platform, pool)));
            }
            let channel = if self.paid {
                messages::price_channel(
                    &mut auth.tx,
                    id,
                    self.previous.filter(|c| c.billing_group.as_deref() == id),
                )
                .await?
            } else {
                None
            };
            let oauth_only = candidate.as_ref().map_or(self.target.oauth_only, |c| {
                c.config["require_oauth_only"] == true
            });
            let require_privacy = candidate.as_ref().map_or(self.target.require_privacy, |c| {
                c.config["require_privacy_set"] == true
            });
            let previous_account = self.first_response.preferred(id);
            let snapshot = self
                .before_dial
                .filter(|r| r.billing_group.as_deref() == id);
            let group = if let Some(c) = candidate {
                let price = snapshot
                    .and_then(|r| r.ranked_price.clone())
                    .unwrap_or_else(|| UserPrice::ranked(&auth.row.user_id, &c.id, &c.plan));
                let gate = if let Some(snapshot) = snapshot {
                    snapshot.profit_gate.clone()
                } else if Some(c.id.as_str()) == primary.as_deref() {
                    self.target.profit_gate.cloned()
                } else if matches!(c.platform.as_str(), "openai" | "grok") {
                    price.ranked_gate(
                        &g.store,
                        &c.id,
                        &c.platform,
                        c.admin_config.as_deref().ok_or_else(Error::storage)?,
                    )?
                } else {
                    None
                };
                Some(Group {
                    id: c.id,
                    subscription: c.subscription_id,
                    price,
                    gate,
                })
            } else {
                None
            };
            let target = openai_ws::Target {
                scheduling: (platform == "openai").then_some(openai_ws::Scheduling {
                    key_id: &auth.row.id,
                    previous_account,
                }),
                session_preference: preference.as_ref(),
                oauth_only,
                require_privacy,
                channel: policy,
                profit_gate: group
                    .as_ref()
                    .map_or(self.target.profit_gate, |c| c.gate.as_ref()),
                use_result_price: self.target.use_result_price
                    || matches!(
                        channel.as_ref().map(|c| c.source),
                        Some(
                            BillingSource::Requested
                                | BillingSource::Upstream
                                | BillingSource::ResponseModel
                        )
                    ),
                ..self.target
            };
            let (account, blocked) = openai_ws::select(
                &mut auth.tx,
                &g.store,
                &pool,
                target,
                self.transport,
                &g.ws.transient,
            )
            .await?;
            compact_blocked |= blocked;
            if let Some(mut account) = account {
                if let Some(prior) = snapshot
                    && prior.account.id == account.id
                {
                    account.preserve_session_binding |= prior.account.preserve_session_binding;
                }
                return Ok(ControlFlow::Break(Scheduled {
                    account: Some(account),
                    compact_blocked,
                    pool,
                    channel,
                    group,
                }));
            }
        }
        Ok(ControlFlow::Break(Scheduled {
            account: None,
            compact_blocked,
            pool: primary_pool,
            channel: None,
            group: None,
        }))
    }
}
