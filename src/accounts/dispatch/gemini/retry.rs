use super::{
    Account, Action,
    count::{Failure, Reply, estimate},
    quota_limits::Exhaustion,
};
use crate::{
    Store,
    accounts::{
        dispatch::{handled_codes, pool::PoolMode},
        probe_account, temp_rules,
    },
};
use chrono::{DateTime, Utc};
use rand::Rng;
use serde_json::Value;
use std::time::{Duration, SystemTime};

pub(in crate::accounts) fn retry_delay(retries: u8) -> Duration {
    let base = 1000u64 << retries.min(4);
    let millis = rand::thread_rng().gen_range(base * 8 / 10..=base * 12 / 10);
    Duration::from_millis(millis)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Policy {
    Default,
    Pool,
    Skipped,
    Matched,
    Cooldown,
}

impl Account {
    fn transient_count_status(&self, status: u16) -> bool {
        if status == 403 {
            return !self.antigravity_oauth()
                && self.oauth_mode().eq_ignore_ascii_case("code_assist");
        }
        matches!(status, 429 | 500 | 502 | 503 | 504 | 529)
    }

    async fn explicit_error_policy(&self, store: &Store, reply: &Reply) -> Result<Policy, Failure> {
        let credentials = &self.fields.credentials;
        if self.kind == "apikey"
            && let Some(codes) = handled_codes(credentials)
        {
            return Ok(
                if codes.is_empty() || codes.contains(&i64::from(reply.status.as_u16())) {
                    Policy::Matched
                } else {
                    Policy::Skipped
                },
            );
        }
        let status = reply.status.as_u16();
        let pool = self.kind == "apikey" && PoolMode::read(credentials).is_some();
        let rules = temp_rules::read(credentials);
        if rules.is_empty() || status == 401 && self.kind == "oauth" {
            return Ok(if pool { Policy::Pool } else { Policy::Default });
        }
        let now = DateTime::<Utc>::from(SystemTime::now()).timestamp();
        let headers = Default::default();
        let change = temp_rules::matched(
            &rules,
            &self.model,
            status,
            &String::from_utf8_lossy(&reply.body).to_lowercase(),
            now,
            pool && status == 401,
            |s| {
                probe_account::echoes_secret(credentials, None, self.proxy.as_ref(), &headers, s)
                    || (self.antigravity_oauth() && self.redact_error_text(s) != s)
            },
        )
        .map_err(|_| Failure::Policy)?;
        if let Some(change) = change {
            let mut tx = store
                .0
                .begin_with("BEGIN IMMEDIATE")
                .await
                .map_err(|_| Failure::Policy)?;
            temp_rules::apply_on(&mut tx, store, &self.id, &self.credential_tag, change, now)
                .await
                .map_err(|_| Failure::Policy)?;
            tx.commit().await.map_err(|_| Failure::Policy)?;
            return Ok(Policy::Cooldown);
        }
        Ok(if pool { Policy::Pool } else { Policy::Default })
    }

    /// Same-account retry is independent of the outer scheduler's failover budget.
    pub(crate) async fn forward_native(
        &self,
        store: &Store,
        body: &Value,
        action: Action,
        personal_key: &str,
        single_account_retry: bool,
        closed: impl std::future::Future<Output = ()>,
    ) -> Result<Reply, Failure> {
        let limit = if self.antigravity_oauth() {
            2
        } else {
            store.8.gemini_retries()
        };
        tokio::pin!(closed);
        let mut retried_quota = None;
        let mut retries = 0;
        let mut internal_errors = 0;
        let start = std::time::Instant::now();
        let mut offered_credits = self.credit_required
            || action == Action::Count
            || !self.antigravity_oauth()
            || !super::credits::available(self.fields.extra.as_ref(), SystemTime::now().into());
        let send = || async {
            if self.credit_required && action != Action::Count {
                self.paid_attempt(store, body, action, start, personal_key)
                    .await?
                    .ok_or(Failure::CreditUnavailable)
            } else {
                self.native_once(store, body.clone(), action, start, false)
                    .await
            }
        };
        loop {
            match send().await {
                Ok(reply) if reply.status.as_u16() < 400 => return Ok(reply),
                Ok(mut reply) => {
                    if self.antigravity_oauth()
                        && super::internal500::matches(reply.status.as_u16(), &reply.body)
                    {
                        internal_errors += 1;
                    } else {
                        internal_errors = 0;
                    }
                    let mut explicit = self.explicit_error_policy(store, &reply).await?;
                    if explicit == Policy::Default
                        && !offered_credits
                        && super::credits::free_quota_exhausted(reply.status.as_u16(), &reply.body)
                    {
                        if futures_util::FutureExt::now_or_never(closed.as_mut()).is_some() {
                            return Err(Failure::Cancelled);
                        }
                        offered_credits = true;
                        match self
                            .paid_attempt(store, body, action, start, personal_key)
                            .await
                        {
                            Ok(Some(next)) if next.status.is_success() => return Ok(next),
                            Ok(_) | Err(Failure::Connect) => (),
                            Err(Failure::EmptyStream) => return Ok(Reply::empty_stream()),
                            Err(err) => return Err(err),
                        }
                    }
                    // A depleted free quota is account-specific even with a short retry delay.
                    // An explicitly enabled credit attempt has already had its single chance.
                    if explicit == Policy::Default
                        && self.antigravity_oauth()
                        && super::credits::free_quota_exhausted(reply.status.as_u16(), &reply.body)
                    {
                        self.cool_model(store, &reply.body, None)
                            .await
                            .map_err(|_| Failure::Policy)?;
                        reply.clear_binding = true;
                        reply.switch_account = true;
                        reply.same_account_retries = None;
                        reply.status = axum::http::StatusCode::SERVICE_UNAVAILABLE;
                        reply.body.clear();
                        return Ok(reply);
                    }
                    let mut finished_backoff = false;
                    let mut quota = None;
                    if explicit == Policy::Default
                        && self.antigravity_oauth()
                        && matches!(reply.status.as_u16(), 429 | 503)
                    {
                        match self.model_quota(&reply.body, personal_key) {
                            Some(info)
                                if retried_quota.is_none()
                                    && (matches!(info, Exhaustion::Capacity(_))
                                        || (single_account_retry
                                            && reply.status.as_u16() == 503)) =>
                            {
                                reply = match self
                                    .retry_in_place(
                                        info,
                                        reply,
                                        personal_key,
                                        closed.as_mut(),
                                        send,
                                    )
                                    .await
                                {
                                    Ok(next) if next.status.as_u16() < 400 => return Ok(next),
                                    Ok(next) => next,
                                    Err(Failure::EmptyStream) => return Ok(Reply::empty_stream()),
                                    Err(err) => return Err(err),
                                };
                                finished_backoff = true;
                                explicit = self.explicit_error_policy(store, &reply).await?;
                            }
                            Some(Exhaustion::Rate(info)) => quota = Some(info),
                            _ => {}
                        }
                    }
                    if action == Action::Count && reply.insufficient_scope {
                        return Ok(Reply::local(estimate(body), reply.request_id));
                    }
                    let status = reply.status.as_u16();
                    if explicit == Policy::Default && status == 400 {
                        let doc = serde_json::from_slice::<Value>(&reply.body).unwrap_or_default();
                        if doc
                            .pointer("/error/message")
                            .or_else(|| doc.get("message"))
                            .and_then(Value::as_str)
                            .is_some_and(|msg| {
                                msg.to_ascii_lowercase()
                                    .contains("invalid project resource name")
                            })
                        {
                            reply.switch_account = true;
                            reply.same_account_retries = Some(3);
                            return Ok(reply);
                        }
                    }
                    let mut stop_retry = finished_backoff;
                    if self.antigravity_oauth()
                        && !finished_backoff
                        && explicit == Policy::Default
                        && matches!(status, 429 | 503)
                    {
                        // Quota is account/model specific. A generic 503 carries no account penalty.
                        if retried_quota.is_none()
                            && let Some(short) =
                                quota.as_ref().filter(|q| q.wait < Duration::from_secs(7))
                        {
                            let wait = short.wait.max(Duration::from_secs(1));
                            tokio::select! {
                                biased;
                                _ = &mut closed => return Err(Failure::Cancelled),
                                _ = tokio::time::sleep(wait) => {}
                            }
                            retried_quota = quota;
                            continue;
                        }
                        if let Some(scoped) = quota.as_ref().or(retried_quota.as_ref()) {
                            self.cool_model(store, &reply.body, Some(scoped))
                                .await
                                .map_err(|_| Failure::Policy)?;
                            // The fixed gateway translates a quota switch signal into HTTP 503.
                            reply.clear_binding = true;
                            reply.switch_account = true;
                            reply.status = axum::http::StatusCode::SERVICE_UNAVAILABLE;
                            reply.body.clear();
                            return Ok(reply);
                        }
                        if status == 429 {
                            let now = DateTime::<Utc>::from(SystemTime::now());
                            stop_retry = super::cooldown::provider_reset(now, &reply.body)
                                .is_some_and(|t| t > now.timestamp());
                            if stop_retry || retries >= limit {
                                self.cool_model(store, &reply.body, None)
                                    .await
                                    .map_err(|_| Failure::Policy)?;
                            }
                        }
                    } else if !self.antigravity_oauth()
                        && status == 429
                        && matches!(explicit, Policy::Default | Policy::Matched)
                    {
                        self.observe_rate_limit(store, &reply.body)
                            .await
                            .map_err(|_| Failure::Policy)?;
                    }
                    if stop_retry
                        || explicit != Policy::Default
                        || !self.transient_count_status(status)
                        || (action != Action::Count
                            && (retries >= limit || reply.insufficient_scope))
                    {
                        if explicit == Policy::Default && retries == 2 && internal_errors == 3 {
                            self.record_internal_round(store)
                                .await
                                .map_err(|_| Failure::Policy)?;
                        }
                        if matches!(explicit, Policy::Default | Policy::Matched) {
                            self.observe_final_status(store, status)
                                .await
                                .map_err(|_| Failure::Policy)?;
                        }
                        reply.switch_account =
                            matches!(explicit, Policy::Matched | Policy::Cooldown)
                                || matches!(status, 401 | 403 | 429)
                                || status >= 500;
                        reply.hide_error = explicit == Policy::Skipped && !reply.switch_account;
                        if reply.switch_account
                            && matches!(explicit, Policy::Pool | Policy::Skipped)
                            && let Some(pool) = PoolMode::read(&self.fields.credentials)
                        {
                            reply.same_account_retries = pool.retries(status);
                        }
                        return Ok(reply);
                    }
                }
                Err(Failure::EmptyStream) => return Ok(Reply::empty_stream()),
                Err(Failure::Connect) => internal_errors = 0,
                Err(Failure::Transport) if action == Action::Count => (),
                Err(e) => return Err(e),
            }
            if retries >= limit {
                return match action {
                    Action::Count => Ok(Reply::local(estimate(body), None)),
                    Action::Generate | Action::Stream => Err(Failure::Connect),
                };
            }
            let delay = retry_delay(retries);
            tokio::select! {
                biased;
                _ = &mut closed => return Err(Failure::Cancelled),
                _ = tokio::time::sleep(delay) => {}
            }
            retries += 1;
        }
    }

    pub(crate) async fn exhausted_retries(
        &self,
        store: &Store,
        status: u16,
    ) -> crate::accounts::Result<()> {
        let reason = match status {
            400 => "retryable upstream bad request",
            502 => "empty stream response",
            _ => return Ok(()),
        };
        let now = DateTime::<Utc>::from(SystemTime::now()).timestamp();
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        temp_rules::apply_on(
            &mut tx,
            store,
            &self.id,
            &self.credential_tag,
            temp_rules::Change::Account {
                until: now + 60,
                reason: reason.into(),
            },
            now,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
