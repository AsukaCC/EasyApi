//! Authenticate once at the HTTP boundary. Later slot or billing rechecks do not
//! create additional ingress records for a previously admitted request.
use super::{
    Error, Gateway, Result, credential,
    error_events::{Attempt, Endpoint},
    usage,
};
use axum::{extract::ConnectInfo, http::request::Parts};
use std::net::{IpAddr, SocketAddr};

impl Error {
    pub(super) fn ingress_reason(&self) -> Option<&'static str> {
        Some(match self.1 {
            "api_key_in_query_deprecated" => "query_api_key_deprecated",
            "INVALID_API_KEY" => "invalid_api_key",
            "API_KEY_REQUIRED" => "api_key_required",
            "INVALID_AUTH_RATE_LIMITED" => "invalid_auth_rate_limited",
            "API_KEY_AUTH_OVERLOADED" => "api_key_auth_overloaded",
            "API_KEY_DISABLED" => "api_key_disabled",
            "ACCESS_DENIED" => "ip_restricted",
            "USER_INACTIVE" => "user_inactive",
            "GROUP_DELETED" => "group_deleted",
            "GROUP_DISABLED" => "group_disabled",
            "GROUP_NOT_ALLOWED" => "group_not_allowed",
            "permission_error" if self.2 == usage::UNASSIGNED_GROUP => "group_unassigned",
            _ => return None,
        })
    }
}
impl Gateway {
    pub(super) async fn authenticate<'a>(
        &self,
        parts: &'a Parts,
        billing: bool,
        attempt: Option<(&mut Option<Attempt>, Endpoint)>,
    ) -> Result<(&'a str, Option<IpAddr>, usage::Authorized)> {
        self.authenticate_using(parts, billing, attempt, |parts| {
            credential(&parts.headers, parts.uri.query().unwrap_or(""))
        })
        .await
    }

    pub(super) async fn authenticate_using<'a, K: AsRef<str>>(
        &self,
        parts: &'a Parts,
        billing: bool,
        attempt: Option<(&mut Option<Attempt>, Endpoint)>,
        extract: impl FnOnce(&'a Parts) -> Result<K>,
    ) -> Result<(K, Option<IpAddr>, usage::Authorized)> {
        use crate::settings::ops::system_logs::access;
        access::admitted_gateway();
        let direct = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip().to_canonical());
        let peer = if let Some(cached) = parts.extensions.get::<access::Peer>() {
            cached.0
        } else {
            crate::settings::reported_ip(
                &mut *self.store.0.acquire().await?,
                &parts.headers,
                direct,
                parts.extensions.get::<crate::TrustedProxies>(),
            )
            .await?
        };
        let abuse_ip = peer.map(crate::settings::ops::ingress::normalize);
        let result: Result<_> = async {
            self.failures.check(abuse_ip)?;
            let key = extract(parts)?;
            let slot = self.lookups.acquire()?;
            let admission = if !billing
                && matches!(
                    parts.uri.path(),
                    super::key_billing::PATH | super::key_billing::LEGACY
                ) {
                usage::Admission::BillingInfo
            } else {
                usage::Admission::for_charge(billing)
            };
            let auth = usage::authorize_with_attempt(
                self,
                key.as_ref(),
                peer,
                admission,
                false,
                Some(slot),
                attempt,
            )
            .await?;
            Ok((key, peer, auth))
        }
        .await;
        if let Err(error) = &result
            && let Some(reason) = error.ingress_reason()
        {
            let reason = if reason == "api_key_required"
                && ["authorization", "x-api-key", "x-goog-api-key"]
                    .iter()
                    .any(|name| {
                        parts
                            .headers
                            .get(*name)
                            .is_some_and(|v| !v.as_bytes().is_empty())
                    }) {
                "invalid_api_key"
            } else {
                reason
            };
            access::rejected(reason);
            let principal = error.5.as_deref().map(|(u, k)| (u.as_str(), k.as_str()));
            self.store
                .2
                .ingress
                .record(reason, parts.uri.path(), peer, principal);
            if matches!(
                reason,
                "invalid_api_key" | "api_key_required" | "query_api_key_deprecated"
            ) {
                self.failures.record(abuse_ip)?;
            }
        }
        result
    }
}

/// Keep only the public identity fields while the request body is read or audited.
pub(super) struct ModerationPrincipal {
    pub(super) owner: String,
    pub(super) key: String,
    group: Option<String>,
    pub(super) provider: String,
    pub(super) resolved_platform: Option<&'static str>,
}

impl From<&usage::Record> for ModerationPrincipal {
    fn from(row: &usage::Record) -> Self {
        Self {
            owner: row.user_id.clone(),
            key: row.id.clone(),
            group: row.group_id.clone(),
            provider: row.group_platform.clone().unwrap_or_default(),
            resolved_platform: None,
        }
    }
}

impl ModerationPrincipal {
    pub(super) fn matches_binding(&self, row: &usage::Record) -> bool {
        self.owner == row.user_id
            && self.key == row.id
            && self.group == row.group_id
            && self.provider == row.group_platform.as_deref().unwrap_or_default()
    }

    pub(super) async fn check(
        &self,
        g: &Gateway,
        endpoint: &str,
        stage: &str,
        model: &str,
        body: crate::settings::risk_control::Body<'_>,
    ) -> Result<()> {
        use crate::settings::risk_control::{Body, CheckInput, check, policy_for};
        // The native handler audits the validated wire model after group forwarding.
        let native = matches!(body, Body::SystemOne(_));
        let model = if native {
            super::responses_ws::http::systemone::MODEL
        } else {
            model
        };
        let (legacy_cfg, guard_cfg) = tokio::join!(
            policy_for(&g.store, self.group.as_deref(), model),
            crate::settings::prompt_audit::policy_for(&g.store, self.group.as_deref())
        );
        if legacy_cfg.is_none() && matches!(guard_cfg, Ok(None)) {
            return Ok(());
        }
        let resolved = if native {
            Some("typesafe".to_owned())
        } else if matches!(body, Body::Embeddings(_)) {
            Some("openai".to_owned())
        } else {
            None
        };
        let input = CheckInput {
            user: &self.owner,
            key: &self.key,
            group: self.group.as_deref(),
            provider: self
                .resolved_platform
                .or(resolved.as_deref())
                .unwrap_or(&self.provider),
            endpoint,
            model,
        };
        let legacy = async { check(&g.store, legacy_cfg.as_ref()?, input, body).await };
        let (moderation, guard) = tokio::join!(legacy, async {
            match guard_cfg {
                Ok(Some(cfg)) => {
                    crate::settings::prompt_audit::audit(&g.store, &cfg, input, body, stage).await
                }
                Ok(None) => None,
                Err(code) => Some(code),
            }
        });
        if let Some((status, message)) = moderation {
            return Err(Error::new(status, "content_policy_violation", &message));
        }
        match guard {
            Some("prompt_guard_blocked") => Err(Error::new(
                403,
                "prompt_guard_blocked",
                "提示词安全审计拒绝了该请求，请调整输入后重试",
            )),
            Some(code) => Err(Error::new(
                503,
                code,
                "提示词安全审计暂时不可用，请稍后重试",
            )),
            None => Ok(()),
        }
    }
}
