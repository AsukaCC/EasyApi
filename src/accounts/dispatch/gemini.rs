//! Account selection for calls on the Gemini wire protocol.
pub(in crate::accounts) mod antigravity;
mod collect;
pub(crate) use antigravity::thinking_level;
mod cooldown;
mod credits;
pub(in crate::accounts) mod internal500;
pub(crate) use credits::{CreditPermit, free_quota_exhausted};
pub(in crate::accounts) mod quota_limits;
pub(crate) use quota_limits::messages_rate_limit;

pub(crate) use crate::accounts::gemini_request::Action;

pub(crate) mod count;
mod public_error;
mod retry;
pub(in crate::accounts) use retry::retry_delay;
mod schema;
use super::{Unavailable, mapped, retired};
use crate::{
    Store,
    accounts::{
        crypto, dto::PrivateFields, models, profit_control::Gate, quota, refresh, temp_rules,
    },
    gemini_config::safe_path_segment,
    model_channels::Routing,
    proxies::ForwardProxy,
};
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
pub(crate) use schema::request as normalize_request_schema;
use sqlx::SqliteConnection;
use std::{cmp::Reverse, time::SystemTime};

pub(crate) const SEARCH_MODEL: &str = "gemini-2.5-flash";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MessagesMode {
    Agent,
    WebSearch,
}

#[derive(Clone, Copy)]
pub(crate) struct MessagesAccounts {
    pub oauth_mode: Option<MessagesMode>,
    pub allow_refresh: bool,
    pub oauth_only: bool,
    pub require_privacy: bool,
}

pub(crate) enum Groups<'a> {
    Bound(&'a [String]),
    // Resolved on the authenticated group's configured fallback chain in this transaction.
    ConfiguredFallback(&'a str),
}

pub(crate) struct Selection<'a> {
    pub platform: &'static str,
    pub messages: Option<MessagesAccounts>,
    pub user: &'a str,
    pub groups: Groups<'a>,
    pub model: &'a str,
    pub messages_channel_model: Option<&'a str>,
    pub exact_alias: Option<&'a str>,
    pub generation_level: Option<&'a str>,
    pub channel: &'a Routing,
    pub gate: Option<&'a Gate>,
    pub excluded: &'a [String],
    pub preferred: Option<&'a str>,
    pub held: Option<&'a str>,
}
pub(crate) struct Account {
    pub id: String,
    pub platform: &'static str,
    pub model: String,
    pub meter_quota: bool,
    pub single_account_group: bool,
    credit_required: bool,
    requested_model: String,
    pub proxy: Option<ForwardProxy>,
    pub(super) kind: String,
    pub(super) fields: PrivateFields,
    envelope: Vec<u8>,
    credential_tag: Vec<u8>,
}
fn messages_token_due(fields: &PrivateFields, now: DateTime<Utc>) -> bool {
    fields
        .credentials
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .is_none_or(|s| s.trim().is_empty())
        || refresh::grok::expiry(&fields.credentials)
            .is_none_or(|expiry| expiry <= now + chrono::Duration::minutes(3))
}

impl Account {
    pub(crate) fn messages_route(
        self,
        wire_model: String,
        oauth_mode: Option<MessagesMode>,
        policy: &crate::gemini_config::UpstreamPolicy,
    ) -> Option<super::Route> {
        if self.platform != "antigravity" || !matches!(self.kind.as_str(), "upstream" | "oauth") {
            return None;
        }
        let credential = |name| self.fields.credentials.get(name)?.as_str().map(str::trim);
        let oauth = self.antigravity_oauth();
        let search = oauth && oauth_mode == Some(MessagesMode::WebSearch);
        let quota_model = if search {
            SEARCH_MODEL.to_owned()
        } else {
            self.model.clone()
        };
        let handled_codes = if oauth {
            None
        } else {
            super::handled_codes(&self.fields.credentials)
        };
        let rules = if oauth {
            temp_rules::read(&self.fields.credentials)
        } else {
            Vec::new()
        };
        let (base, endpoint, mut token, oauth_context) = if oauth {
            let mut wire = self
                .antigravity_wire(policy, serde_json::Value::Null, false)
                .ok()?;
            if search {
                wire.payload["model"] = SEARCH_MODEL.into();
                wire.payload["requestType"] = "web_search".into();
            }
            (
                wire.url.clone(),
                wire.url,
                axum::http::HeaderValue::from_str(credential("access_token")?).ok()?,
                Some(Box::new(super::OAuthMessages {
                    credit_required: self.credit_required,
                    credit_available: credits::available(
                        self.fields.extra.as_ref(),
                        SystemTime::now().into(),
                    ),
                    requested_model: self.requested_model,
                    envelope: wire.payload,
                    headers: wire.headers,
                    credentials: self.fields.credentials,
                })),
            )
        } else {
            let base = policy.validated_base(credential("base_url")?)?;
            if base.query().is_some() || base.fragment().is_some() {
                return None;
            }
            let mut endpoint = base.clone();
            endpoint
                .path_segments_mut()
                .ok()?
                .pop_if_empty()
                .extend(["v1", "messages"]);
            let token = axum::http::HeaderValue::from_str(credential("api_key")?).ok()?;
            (base, endpoint, token, None)
        };
        if token.is_empty() {
            return None;
        }
        token.set_sensitive(true);
        Some(super::Route {
            account_id: self.id,
            proxy: self.proxy,
            ollama_usage_group: String::new(),
            meter_quota: self.meter_quota,
            authorization: super::Authorization::Stored(token),
            profile_meter: None,
            model: if oauth { self.model } else { wire_model },
            destination: crate::accounts::http_destination::Destination::new(
                &base,
                endpoint,
                !policy.allow_private_hosts,
            ),
            pool: None,
            rules,
            handled_codes,
            credential_tag: self.credential_tag,
            request_id_header: None,
            overrides: Default::default(),
            passthrough: true,
            intercept_warmup: false,
            web_search_override: Some(false),
            bearer: true,
            antigravity_model: Some(quota_model),
            direct_oauth: None,
            session_binding: None,
            oauth_messages: oauth_context,
        })
    }

    pub(crate) fn regional_vertex_price(
        &self,
        payload: &serde_json::Map<String, serde_json::Value>,
    ) -> bool {
        self.platform == "gemini"
            && self.kind == "service_account"
            && crate::accounts::vertex::regional_google_price(
                &self.fields,
                &self.model,
                crate::accounts::gemini_request::cached_location_fields(payload),
            )
    }

    pub(crate) fn echoes_secret(&self, message: &str) -> bool {
        crate::accounts::probe_account::echoes_secret(
            &self.fields.credentials,
            None,
            self.proxy.as_ref(),
            &Default::default(),
            message,
        )
    }
    fn oauth_mode(&self) -> &str {
        if self.kind != "oauth" {
            return "";
        }
        let field = |key: &str| {
            self.fields
                .credentials
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim()
        };
        match field("oauth_type") {
            "" if !field("project_id").is_empty() => "code_assist",
            mode => mode,
        }
    }

    pub fn needs_refresh(&self, count: bool) -> bool {
        if self.antigravity_oauth() {
            return !count
                && refresh::grok::expiry(&self.fields.credentials).is_none_or(|t| {
                    t <= DateTime::<Utc>::from(SystemTime::now()) + chrono::Duration::minutes(3)
                });
        }
        self.platform == "gemini"
            && self.kind == "oauth"
            && refresh::grok::expiry(&self.fields.credentials).is_some_and(|expiry| {
                expiry < DateTime::<Utc>::from(SystemTime::now()) + chrono::Duration::minutes(3)
            })
    }
    pub fn messages_refresh_due(&self) -> bool {
        self.antigravity_oauth() && messages_token_due(&self.fields, SystemTime::now().into())
    }

    pub async fn refresh(&self, store: &Store) -> crate::accounts::Result<()> {
        self.refresh_token(store, true).await
    }

    pub async fn refresh_for_messages(&self, store: &Store) -> crate::accounts::Result<()> {
        use crate::proxies::Error;
        use std::time::Duration;
        let attempt = async {
            match self.refresh_token(store, false).await {
                Err(Error::Storage) => Err(Error::Storage),
                Err(Error::ProxyFailure(
                    axum::http::StatusCode::CONFLICT,
                    "ACCOUNT_REFRESH_IN_PROGRESS",
                    _,
                )) => refresh::wait_for_lease(&store.0, &self.id).await,
                // The caller will check for fresh credentials and alternative accounts.
                _ => Ok(()),
            }
        };
        tokio::time::timeout(Duration::from_secs(8), attempt)
            .await
            .unwrap_or(Ok(()))
    }

    async fn refresh_token(
        &self,
        store: &Store,
        lookup_project: bool,
    ) -> crate::accounts::Result<()> {
        refresh::rotate_google_account_token(
            store,
            self.platform,
            &self.id,
            &self.envelope,
            self.proxy.as_ref().map(|p| p.id.as_str()),
            lookup_project,
        )
        .await
    }
    pub fn antigravity_oauth(&self) -> bool {
        self.platform == "antigravity" && self.kind == "oauth"
    }
}

#[derive(sqlx::FromRow)]
struct Candidate {
    id: String,
    account_type: String,
    proxy_id: Option<String>,
    envelope: Vec<u8>,
    credential_tag: Vec<u8>,
    rate_units: Option<i64>,
    concurrency: i64,
    priority: i64,
    capacity: i64,
    last_used_us: Option<i64>,
}

pub(crate) async fn select(
    store: &Store,
    db: &mut SqliteConnection,
    pick: Selection<'_>,
) -> Result<Account, Unavailable> {
    select_account(store, db, pick, None).await
}

fn account_model<'a>(
    mapping: &'a std::collections::BTreeMap<String, String>,
    name: &'a str,
    variant: Option<&'a str>,
) -> Option<&'a str> {
    let normalized = match name.trim() {
        "gemini-3.1-pro-preview-customtools" => "gemini-3.1-pro-preview",
        name => name,
    };
    variant
        .or_else(|| mapped(mapping, name))
        .or_else(|| mapped(mapping, normalized))
        .or_else(|| mapping.is_empty().then_some(name))
        .filter(|m| !m.is_empty() && !retired(m))
}

pub(crate) async fn select_account(
    store: &Store,
    db: &mut SqliteConnection,
    pick: Selection<'_>,
    only_account: Option<&str>,
) -> Result<Account, Unavailable> {
    let now = DateTime::<Utc>::from(SystemTime::now());
    let (groups, fallback, group_count) = match pick.groups {
        Groups::Bound(ids) => (serde_json::to_string(ids), None, ids.len()),
        Groups::ConfiguredFallback(id) => (serde_json::to_string(&[id]), Some(id), 1),
    };
    let groups = groups.map_err(|_| Unavailable::Storage)?;
    let all = store.8.simple_mode && group_count <= 1;
    let mut rows = sqlx::query_as::<_,Candidate>(
        "SELECT a.id,a.account_type,a.proxy_id,d.envelope,d.credential_tag,d.rate_units,d.concurrency,
                d.priority,max(1,coalesce(d.load_factor,d.concurrency)) capacity,d.last_used_us
         FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.platform=?1 AND (?8 IS NULL OR a.id=?8) AND a.deleted_at IS NULL AND d.status='active' AND d.schedulable
           AND coalesce(d.temp_unschedulable_until,0)<=?2 AND coalesce(d.overload_until,0)<=?2
           AND coalesce(d.rate_limit_reset_at,0)<=?2 AND (NOT d.auto_pause OR d.expires_at IS NULL OR d.expires_at>?2)
           AND (?3 OR (json_array_length(?4)=0 AND NOT EXISTS (
                 SELECT 1 FROM upstream_account_groups ag WHERE ag.account_id=a.id))
             OR EXISTS (SELECT 1 FROM upstream_account_groups ag JOIN groups g ON g.id=ag.group_id
                 WHERE ag.account_id=a.id AND ag.group_id IN (SELECT value FROM json_each(?4))
                   AND g.deleted_at IS NULL AND g.status='active'
                   AND (g.id=?9 OR CASE WHEN g.subscription_type='subscription' THEN ?7 OR EXISTS(
                     SELECT 1 FROM user_subscriptions s WHERE s.group_id=g.id AND s.user_id=?5
                       AND s.deleted_at IS NULL AND s.status='active' AND s.expires_at_us>?6)
                     ELSE NOT g.is_exclusive OR EXISTS (SELECT 1 FROM user_allowed_groups ua
                       WHERE ua.group_id=g.id AND ua.user_id=?5) END))) ORDER BY a.id")
        .bind(pick.platform).bind(now.timestamp()).bind(all).bind(groups).bind(pick.user)
        .bind(now.timestamp_micros()).bind(store.8.simple_mode).bind(only_account).bind(fallback).fetch(&mut *db);
    type Rank = (bool, Reverse<bool>, Reverse<bool>, i64, i64, Option<i64>);
    let mut best: Option<(Rank, Candidate, PrivateFields, String, bool, bool)> = None;
    let mut restricted = false;
    let mut mismatch = false;
    let mut group_accounts = 0usize;
    while let Some(row) = rows.try_next().await.map_err(|_| Unavailable::Storage)? {
        // The fixed handler counts schedulable group members before filtering for a particular request.
        group_accounts += 1;
        let mode = pick
            .messages
            .and_then(|m| m.oauth_mode)
            .filter(|_| row.account_type == "oauth");
        let oauth_messages = mode.is_some();
        if (pick.messages.is_some() && row.account_type != "upstream" && !oauth_messages)
            || (pick.messages.is_some_and(|m| m.oauth_only) && row.account_type != "oauth")
            || pick.excluded.contains(&row.id)
            || pick.gate.is_some_and(|gate| !gate.allows(row.rate_units))
        {
            continue;
        }
        let fields =
            crypto::open(&store.1, &row.id, &row.envelope).map_err(|_| Unavailable::Storage)?;
        if pick.messages.is_some_and(|m| m.require_privacy)
            && fields
                .extra
                .as_ref()
                .and_then(|e| e.get("privacy_mode"))
                .and_then(serde_json::Value::as_str)
                != Some("privacy_set")
        {
            continue;
        }
        if oauth_messages {
            let refreshable = pick.messages.is_some_and(|m| m.allow_refresh)
                && fields
                    .credentials
                    .get("refresh_token")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
            if antigravity::project(&fields).is_none()
                || messages_token_due(&fields, now) && !refreshable
            {
                continue;
            }
        }
        let mapping = models::model_map(fields.credentials.get("model_mapping"));
        if pick.exact_alias.is_some_and(|alias| {
            mapping
                .get(alias)
                .is_none_or(|value| value.trim().is_empty())
        }) {
            mismatch = true;
            continue;
        }
        let variant = pick
            .generation_level
            .filter(|_| pick.platform == "antigravity" && row.account_type == "oauth")
            .and_then(|level| antigravity::variant(&mapping, pick.model, level));
        // Messages schedules on the input model. Native Gemini already applied
        // the channel mapping before entering its scheduler.
        let Some(scheduled) = account_model(&mapping, pick.model, variant) else {
            mismatch = true;
            continue;
        };
        if pick.channel.upstream_restricted(pick.platform, scheduled) {
            restricted = true;
            continue;
        }
        let model = match (oauth_messages, pick.messages_channel_model) {
            (true, Some(forwarded)) => {
                let Some(model) = account_model(&mapping, forwarded, None) else {
                    mismatch = true;
                    continue;
                };
                model
            }
            (false, Some(forwarded)) => forwarded,
            _ => scheduled,
        };
        // Native Google requests embed the model in a URL. Messages
        // passthrough writes the channel target into a JSON field.
        if (pick.messages_channel_model.is_none() || oauth_messages) && !safe_path_segment(model) {
            mismatch = true;
            continue;
        }
        if oauth_messages && !model.starts_with("claude-") {
            continue;
        }
        let extra = fields.extra.as_ref();
        let quota_model = if mode == Some(MessagesMode::WebSearch) {
            SEARCH_MODEL
        } else {
            model
        };
        let restricted_by_quota = temp_rules::model_blocked(extra, model, now.timestamp_micros())
            || (scheduled != model
                && temp_rules::model_blocked(extra, scheduled, now.timestamp_micros()))
            || (quota_model != model
                && temp_rules::model_blocked(extra, quota_model, now.timestamp_micros()))
            || temp_rules::model_blocked(extra, pick.model, now.timestamp_micros())
            || (pick.platform == "antigravity"
                && quota_limits::shared_limit(quota_model).is_some_and(|key| {
                    temp_rules::exact_model_blocked(extra, key, now.timestamp_micros())
                }));
        if restricted_by_quota
            && !(pick.platform == "antigravity"
                && row.account_type == "oauth"
                && credits::available(extra, now)
                && !credits::stopped_by_rule(extra, model, pick.model, now)
                && (scheduled == model
                    || !credits::stopped_by_rule(extra, scheduled, pick.model, now))
                && (quota_model == model
                    || !credits::stopped_by_rule(extra, quota_model, pick.model, now)))
        {
            continue;
        }
        let Some(meter) = quota::eligibility(extra, now) else {
            continue;
        };
        let held = pick.held == Some(&row.id);
        let active = i64::from(store.2.accounts.get(&row.id))
            .saturating_sub(i64::from(held))
            .max(0);
        let rank = (
            row.concurrency > 0 && active >= row.concurrency,
            Reverse(held),
            Reverse(pick.preferred == Some(row.id.as_str())),
            row.priority,
            active * 100 / row.capacity,
            row.last_used_us,
        );
        if best.as_ref().is_none_or(|(old, ..)| rank < *old) {
            best = Some((
                rank,
                row,
                fields,
                model.to_owned(),
                meter,
                restricted_by_quota,
            ));
        }
    }
    drop(rows);
    let (_, row, fields, model, meter_quota, credit_required) = best.ok_or(if restricted {
        Unavailable::Channel
    } else if mismatch {
        Unavailable::Model
    } else {
        Unavailable::Capacity
    })?;
    let proxy = match row.proxy_id {
        Some(id) => Some(
            ForwardProxy::load(db, &store.1, &id)
                .await
                .map_err(|_| Unavailable::Storage)?,
        ),
        None => None,
    };
    Ok(Account {
        credit_required,
        requested_model: pick.messages_channel_model.unwrap_or(pick.model).into(),
        single_account_group: pick.platform == "antigravity" && group_accounts == 1,
        id: row.id,
        platform: pick.platform,
        kind: row.account_type,
        envelope: row.envelope,
        credential_tag: row.credential_tag,
        fields,
        model,
        meter_quota,
        proxy,
    })
}
