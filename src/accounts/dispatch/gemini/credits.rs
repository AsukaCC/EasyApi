//! Provider-paid overages use an explicit account setting and the same receipt
//! as the definitively rejected free-quota attempt.
use super::{
    Account, Action,
    count::{Failure, Reply},
};
use crate::{
    Store,
    accounts::{
        crypto,
        dto::Object,
        overages::{ENABLED, SCOPE},
        quota, temp_rules,
    },
};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::time::{Instant, SystemTime};

pub(super) fn available(extra: Option<&Object>, now: DateTime<Utc>) -> bool {
    extra.and_then(|v| v.get(ENABLED)).and_then(Value::as_bool) == Some(true)
        && !temp_rules::exact_model_blocked(extra, SCOPE, now.timestamp_micros())
}

pub(super) fn stopped_by_rule(
    extra: Option<&Object>,
    model: &str,
    requested: &str,
    now: DateTime<Utc>,
) -> bool {
    let limits = extra.and_then(|e| e.get("model_rate_limits"));
    [
        Some(model),
        Some(requested),
        super::quota_limits::shared_limit(model),
        (model.to_ascii_lowercase().contains("fable")
            || requested.to_ascii_lowercase().contains("fable"))
        .then_some("claude-fable-5"),
    ]
    .into_iter()
    .flatten()
    .any(|name| {
        temp_rules::exact_model_blocked(extra, name, now.timestamp_micros())
            && limits
                .and_then(|v| v.get(name))
                .and_then(|v| v["reason"].as_str())
                .is_some_and(|s| !s.is_empty())
    })
}

pub(crate) fn free_quota_exhausted(status: u16, bytes: &[u8]) -> bool {
    if status != 429 {
        return false;
    }
    let body = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    body.contains("quota_exhausted") || body.contains("quota exhausted")
}

pub(crate) struct CreditPermit {
    expired_marker: Option<Value>,
}

struct Identity<'a> {
    id: &'a str,
    tag: &'a [u8],
    proxy: Option<&'a str>,
}

impl Identity<'_> {
    async fn permit(
        &self,
        store: &Store,
        db: &mut sqlx::SqliteConnection,
        requested: &str,
        mapped: &str,
        wire: &str,
    ) -> crate::accounts::Result<Option<CreditPermit>> {
        let now = DateTime::<Utc>::from(SystemTime::now());
        let row: Option<Vec<u8>> = sqlx::query_scalar("SELECT d.envelope FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id
            WHERE a.id=?1 AND d.credential_tag=?2 AND a.deleted_at IS NULL AND a.proxy_id IS ?3 AND d.status='active' AND d.schedulable
            AND a.platform='antigravity' AND a.account_type='oauth'
            AND coalesce(d.temp_unschedulable_until,0)<=?4 AND coalesce(d.overload_until,0)<=?4
            AND coalesce(d.rate_limit_reset_at,0)<=?4 AND (NOT d.auto_pause OR d.expires_at IS NULL OR d.expires_at>?4)")
            .bind(self.id).bind(self.tag).bind(self.proxy)
            .bind(now.timestamp()).fetch_optional(&mut *db).await?;
        let Some(row) = row else { return Ok(None) };
        let fields = crypto::open(&store.1, self.id, &row)?;
        let extra = fields.extra.as_ref();
        if quota::eligibility(extra, now).is_none()
            || stopped_by_rule(extra, mapped, requested, now)
            || (wire != mapped && stopped_by_rule(extra, wire, requested, now))
        {
            return Ok(None);
        }
        Ok(CreditPermit::from_extra(extra, now))
    }

    async fn observe(
        &self,
        store: &Store,
        permit: CreditPermit,
        status: u16,
        bytes: &[u8],
        structured: bool,
    ) -> crate::accounts::Result<()> {
        let now = DateTime::<Utc>::from(SystemTime::now());
        if let Some(change) = permit.change(status, bytes, structured, now) {
            let result = super::quota_limits::save_limit_state(
                store, self.id, self.proxy, self.tag, change, now,
            )
            .await;
            if (200..300).contains(&status) {
                if result.is_err() {
                    eprintln!("Failed to clear expired upstream credit marker");
                }
            } else {
                result?;
            }
        }
        Ok(())
    }
}

impl CreditPermit {
    pub(in crate::accounts) fn from_extra(
        extra: Option<&Object>,
        now: DateTime<Utc>,
    ) -> Option<Self> {
        if !available(extra, now) {
            return None;
        }
        let marker = extra
            .and_then(|v| v.get("model_rate_limits"))
            .and_then(|v| v.get(SCOPE));
        Some(Self {
            expired_marker: marker.cloned(),
        })
    }

    pub(in crate::accounts) fn change(
        &self,
        status: u16,
        bytes: &[u8],
        structured: bool,
        now: DateTime<Utc>,
    ) -> Option<temp_rules::Change> {
        if (200..300).contains(&status) {
            return self
                .expired_marker
                .clone()
                .map(temp_rules::Change::ClearExpiredCredits);
        }
        if (400..500).contains(&status) && status != 408 && !structured {
            let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
            if [
                "google_one_ai",
                "insufficient credit",
                "not enough credit",
                "credit exhausted",
                "credits exhausted",
                "credit balance",
                "minimumcreditamountforusage",
                "minimum credit",
                "resource has been exhausted",
            ]
            .iter()
            .any(|s| text.contains(s))
            {
                return Some(temp_rules::Change::ProviderModelLimits {
                    model: SCOPE.into(),
                    family: None,
                    until: now.timestamp() + 5 * 3600,
                });
            }
        }
        None
    }
}

impl Account {
    pub(super) async fn paid_attempt(
        &self,
        store: &Store,
        body: &Value,
        action: Action,
        start: Instant,
        key: &str,
    ) -> Result<Option<Reply>, Failure> {
        let identity = Identity {
            id: &self.id,
            tag: &self.credential_tag,
            proxy: self.proxy.as_ref().map(|p| p.id.as_str()),
        };
        let permit = {
            let mut db = store.0.acquire().await.map_err(|_| Failure::Policy)?;
            identity
                .permit(
                    store,
                    &mut db,
                    &self.requested_model,
                    &self.model,
                    &self.model,
                )
                .await
                .map_err(|_| Failure::Policy)?
        };
        let Some(permit) = permit else {
            return Ok(None);
        };
        let reply = self
            .native_once(store, body.clone(), action, start, true)
            .await?;
        let structured =
            reply.status.is_client_error() && self.model_quota(&reply.body, key).is_some();
        identity
            .observe(
                store,
                permit,
                reply.status.as_u16(),
                &reply.body,
                structured,
            )
            .await
            .map_err(|_| Failure::Policy)?;
        Ok(Some(reply))
    }
}

impl crate::accounts::dispatch::Route {
    fn credit_identity(&self) -> Identity<'_> {
        Identity {
            id: &self.account_id,
            tag: &self.credential_tag,
            proxy: self.proxy.as_ref().map(|p| p.id.as_str()),
        }
    }

    pub(crate) async fn credit_permit(
        &self,
        store: &Store,
        db: &mut sqlx::SqliteConnection,
    ) -> crate::accounts::Result<Option<CreditPermit>> {
        let Some(oauth) = &self.oauth_messages else {
            return Ok(None);
        };
        self.credit_identity()
            .permit(
                store,
                db,
                &oauth.requested_model,
                &self.model,
                self.antigravity_model.as_deref().unwrap_or(&self.model),
            )
            .await
    }

    pub(crate) async fn observe_paid_messages(
        &self,
        store: &Store,
        permit: CreditPermit,
        status: u16,
        body: &[u8],
    ) -> crate::accounts::Result<()> {
        let structured = (400..500).contains(&status)
            && super::quota_limits::parse_model_quota(body, |_| true).is_some();
        self.credit_identity()
            .observe(store, permit, status, body, structured)
            .await
    }

    fn messages_error_rule(
        &self,
        status: u16,
        body: &[u8],
        now: DateTime<Utc>,
    ) -> crate::accounts::Result<Option<temp_rules::Change>> {
        if self.oauth_messages.is_none() || self.rules.is_empty() || status == 401 {
            return Ok(None);
        }
        temp_rules::matched(
            &self.rules,
            self.antigravity_model.as_deref().unwrap_or(&self.model),
            status,
            &String::from_utf8_lossy(body).to_lowercase(),
            now.timestamp(),
            false,
            |s| self.echoes_secret(s),
        )
    }

    pub(crate) async fn apply_messages_error_rule_on(
        &self,
        store: &Store,
        db: &mut sqlx::SqliteConnection,
        status: u16,
        body: &[u8],
    ) -> crate::accounts::Result<bool> {
        let now = DateTime::<Utc>::from(SystemTime::now());
        let Some(change) = self.messages_error_rule(status, body, now)? else {
            return Ok(false);
        };
        temp_rules::apply_on(
            db,
            store,
            &self.account_id,
            &self.credential_tag,
            change,
            now.timestamp(),
        )
        .await?;
        Ok(true)
    }

    pub(crate) async fn apply_messages_error_rule(
        &self,
        store: &Store,
        status: u16,
        body: &[u8],
    ) -> crate::accounts::Result<bool> {
        let now = SystemTime::now().into();
        let Some(change) = self.messages_error_rule(status, body, now)? else {
            return Ok(false);
        };
        let identity = self.credit_identity();
        super::quota_limits::save_limit_state(
            store,
            identity.id,
            identity.proxy,
            identity.tag,
            change,
            now,
        )
        .await?;
        Ok(true)
    }

    pub(crate) fn permits_credit_retry(&self, body: &[u8]) -> crate::accounts::Result<bool> {
        Ok(!self.custom_codes_enabled()
            && self
                .messages_error_rule(429, body, SystemTime::now().into())?
                .is_none())
    }
}
