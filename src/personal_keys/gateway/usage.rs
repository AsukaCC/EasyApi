use super::{Error, Gateway, Result, admission, allowed};
use crate::{
    groups::{point_number, point_units},
    personal_keys::{crypto, dto::Policy, meters::Meters},
    wallet::Balances,
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::{net::IpAddr, time::SystemTime};

#[derive(sqlx::FromRow)]
pub(super) struct Record {
    pub(super) id: String,
    pub(super) user_id: String,
    pub(super) group_id: Option<String>,
    pub(super) ordered_groups: Option<String>,
    status: String,
    policy: String,
    expires_at: Option<String>,
    last_used_at: Option<String>,
    envelope: Vec<u8>,
    owner_status: Option<String>,
    pub(super) owner_concurrency: i64,
    group_status: Option<String>,
    group_name: Option<String>,
    pub(super) group_type: Option<String>,
    pub(super) group_platform: Option<String>,
    pub(super) group_config: Option<String>,
    pub(super) allows_images: bool,
    pub(super) group_admin_config: Option<String>,
    pub(super) model_forwarding: Option<String>,
    group_deleted: Option<i64>,
    exclusive: Option<bool>,
    granted: bool,
    ungrouped: bool,
    #[sqlx(flatten)]
    pub(super) meters: Meters,
}
// Internal fingerprint runs bill the selected binding even when it is not the Key's first group.
macro_rules! key_record_query {
    ($group:literal,$selector:literal) => { concat!("SELECT k.*,u.status owner_status,coalesce(u.concurrency,0) owner_concurrency,g.status group_status,g.name group_name,g.config group_config,(g.id IS NULL OR json_type(g.config,'$.allow_image_generation') IS 'true') allows_images,g.admin_config group_admin_config,g.model_forwarding,g.subscription_type group_type,g.platform group_platform,g.deleted_at group_deleted,g.is_exclusive exclusive, EXISTS(SELECT 1 FROM user_allowed_groups a WHERE a.user_id=k.user_id AND a.group_id=g.id) granted, s.allow_ungrouped_key_scheduling ungrouped FROM personal_keys k LEFT JOIN users u ON u.id=k.user_id AND u.deleted_at IS NULL LEFT JOIN groups g ON g.id=", $group, " JOIN panel_settings s ON s.singleton=1 WHERE ", $selector, " AND k.deleted_at IS NULL") };
}
const LOOKUP: &str = key_record_query!("k.group_id", "k.lookup=?");

#[derive(Default, serde::Deserialize)]
pub(super) struct GroupTiers {
    pub(super) model_pricing: Option<Vec<super::tariff::group::Rule>>,
    force_openai_fast: bool,
    force_openai_ultrafast: bool,
    pub(super) free_openai_fast: bool,
}
impl GroupTiers {
    pub(super) fn forced(
        &self,
        model: &str,
        supports_forced_ultrafast: bool,
    ) -> Option<super::ServiceTier> {
        use crate::accounts::model_names::{astra, gpt61_profile, gpt62_or_63_profile};
        if supports_forced_ultrafast
            && self.force_openai_ultrafast
            && (gpt62_or_63_profile(model).is_some()
                || astra(model)
                || gpt61_profile(model) == Some("gpt-6.1-sol"))
        {
            return Some(super::ServiceTier::Ultrafast);
        }
        self.force_openai_fast
            .then_some(super::ServiceTier::Priority)
    }
}
impl Record {
    pub(super) fn bound_groups(&self) -> Result<Vec<String>> {
        let groups: Vec<String> =
            serde_json::from_str(self.ordered_groups.as_deref().unwrap_or("[]"))?;
        let ids = super::model_list::unique(groups);
        // Legacy single-group edits can leave group_id outside group_ids.
        // The pinned scheduler falls back to the primary only for an empty list.
        if ids.is_empty() {
            Ok(super::model_list::unique(self.group_id.iter().cloned()))
        } else {
            Ok(ids)
        }
    }
    pub(super) fn forwarding_rules(&self) -> Result<std::collections::BTreeMap<String, String>> {
        Ok(serde_json::from_str(
            self.model_forwarding
                .as_deref()
                .ok_or_else(Error::storage)?,
        )?)
    }
    pub(super) fn forwarded_model(&self, source: &str) -> Result<Option<String>> {
        if self.group_id.is_none() {
            return Ok(None);
        }
        let rules = self.forwarding_rules()?;
        Ok(crate::groups::forwarded_model(&rules, source).map(str::to_owned))
    }
    pub(super) fn messages_policy(&self, paid: bool) -> Result<bool> {
        if self.group_id.is_none() {
            return Ok(true);
        }
        let Some(raw) = self.group_admin_config.as_deref() else {
            return Ok(false);
        };
        Self::supports_messages_policy(raw, paid)
    }
    pub(super) fn supports_messages_policy(raw: &str, paid: bool) -> Result<bool> {
        let cfg: Value = serde_json::from_str(raw)?;
        // The native Messages scheduler handles account routing and profit admission.
        // Count requests share this policy parser and skip paid admission.
        Ok(cfg["profit_control_enabled"].is_boolean()
            && (!paid
                || [
                    "force_openai_fast",
                    "force_openai_ultrafast",
                    "free_openai_fast",
                ]
                .iter()
                .all(|k| cfg[k] == false)))
    }
    pub(super) fn messages_dispatch_model(&self, requested: &str) -> Result<Option<String>> {
        #[derive(serde::Deserialize)]
        struct Config {
            messages_dispatch_model_config: Option<crate::groups::MessagesDispatch>,
        }
        let raw = self
            .group_admin_config
            .as_deref()
            .ok_or_else(Error::storage)?;
        let config: Config = serde_json::from_str(raw)?;
        Ok(config
            .messages_dispatch_model_config
            .unwrap_or_default()
            .resolve(requested))
    }

    pub(super) fn grok_media_tiers(&self) -> Result<GroupTiers> {
        // The media handler suppresses the profit gate used for text dispatch.
        Ok(serde_json::from_str(
            self.group_admin_config
                .as_deref()
                .ok_or_else(Error::storage)?,
        )?)
    }

    pub(super) fn dispatch_tiers(
        &self,
        supports_model_routing: bool,
        profit_handled: bool,
    ) -> Result<Option<GroupTiers>> {
        Self::tiers_from_config(
            self.group_admin_config.as_deref(),
            supports_model_routing,
            profit_handled,
        )
    }

    pub(super) fn tiers_from_config(
        raw: Option<&str>,
        supports_model_routing: bool,
        profit_handled: bool,
    ) -> Result<Option<GroupTiers>> {
        let Some(raw) = raw else {
            return Ok(None);
        };
        let cfg: Value = serde_json::from_str(raw)?;
        if !(cfg["profit_control_enabled"] == false
            || profit_handled && cfg["profit_control_enabled"] == true)
            || !Self::supports_model_routing(&cfg, supports_model_routing)
        {
            return Ok(None);
        }
        Ok(serde_json::from_value(cfg).ok())
    }
    fn supports_model_routing(cfg: &Value, supports_model_routing: bool) -> bool {
        supports_model_routing
            || cfg["model_routing_enabled"] == false
            || (cfg["model_routing_enabled"] == true
                && cfg["model_routing"]
                    .as_object()
                    .is_some_and(|m| m.is_empty()))
    }
    async fn admit(
        &self,
        db: &mut SqliteConnection,
        policy: &Policy,
        now: DateTime<Utc>,
        zone: chrono_tz::Tz,
        writable: bool,
    ) -> Result<bool> {
        let subscription = if self.group_type.as_deref() == Some("subscription") {
            Some(
                admission::Subscription::load(
                    db,
                    &self.user_id,
                    self.group_id.as_deref().ok_or_else(Error::storage)?,
                    now,
                )
                .await?,
            )
        } else {
            None
        };
        let exhausted = || Error::new(429, "API_KEY_QUOTA_EXHAUSTED", "API key 额度已用完");
        if self.status == "quota_exhausted" {
            return Err(exhausted());
        }
        if self.status == "expired"
            || self
                .expires_at
                .as_deref()
                .map(DateTime::parse_from_rfc3339)
                .transpose()
                .map_err(|_| Error::storage())?
                .is_some_and(|end| now > end)
        {
            return Err(Error::new(403, "API_KEY_EXPIRED", "API key 已过期"));
        }
        let quota = limit(policy.quota.as_ref())?;
        if quota > 0 && units(&self.meters.quota_used, 8)? >= quota {
            return Err(exhausted());
        }
        if let Some(sub) = subscription {
            return sub
                .validate(
                    db,
                    self.group_config.as_deref().ok_or_else(Error::storage)?,
                    now,
                    zone,
                    writable,
                )
                .await;
        }
        let wallet = wallet(db, &self.user_id).await?;
        let [recharge, bonus, ..] = wallet.amounts().ok_or_else(Error::storage)?;
        let mut net = recharge;
        net.add(bonus).ok_or_else(Error::storage)?;
        if net <= Default::default() {
            return Err(Error::new(
                403,
                "INSUFFICIENT_BALANCE",
                "Insufficient account balance",
            ));
        }
        Ok(true)
    }
    fn identify_rejection(&self, mut error: Error) -> Error {
        let user = if self.owner_status.is_some() {
            self.user_id.as_str()
        } else {
            "00000000-0000-0000-0000-000000000000"
        };
        error.5 = Some(Box::new((user.to_owned(), self.id.clone())));
        error
    }
    fn authorize(&self, peer: Option<IpAddr>, policy: &Policy) -> Result<()> {
        if !matches!(
            self.status.as_str(),
            "active" | "expired" | "quota_exhausted"
        ) {
            return Err(Error::new(401, "API_KEY_DISABLED", "API key is disabled"));
        }
        if !allowed(peer, policy)? {
            return Err(Error::new(
                403,
                "ACCESS_DENIED",
                &format!(
                    "Access denied. Your IP is {}",
                    peer.map_or_else(|| "unknown".into(), |p| p.to_string())
                ),
            ));
        }
        self.authorize_owner_and_group()
    }
    fn authorize_owner_and_group(&self) -> Result<()> {
        match self.owner_status.as_deref() {
            None => {
                return Err(Error::new(
                    401,
                    "USER_NOT_FOUND",
                    "User associated with API key not found",
                ));
            }
            Some("active") => (),
            _ => {
                return Err(Error::new(
                    401,
                    "USER_INACTIVE",
                    "User account is not active",
                ));
            }
        }
        if self.group_id.is_some() {
            if self.group_deleted.is_some()
                || self
                    .group_status
                    .as_deref()
                    .is_none_or(|s| s.eq_ignore_ascii_case("deleted"))
            {
                return Err(Error::new(403, "GROUP_DELETED", "API Key 所属分组已删除"));
            }
            if self.group_status.as_deref() != Some("active")
                || !matches!(self.group_platform.as_deref(), Some("openai"))
            {
                return Err(Error::new(403, "GROUP_DISABLED", "API Key 所属分组已停用"));
            }
            if self.group_type.as_deref() != Some("subscription")
                && self.exclusive == Some(true)
                && !self.granted
            {
                return Err(Error::new(
                    403,
                    "GROUP_NOT_ALLOWED",
                    "API Key 所属专属分组不再允许当前用户使用",
                ));
            }
        }
        Ok(())
    }
}
pub(super) struct Authorized {
    pub tx: sqlx::Transaction<'static, sqlx::Sqlite>,
    pub row: Record,
    pub client_ip: Option<IpAddr>,
    pub now: DateTime<Utc>,
    pub zone: chrono_tz::Tz,
    pub policy: Policy,
    pub subscription_id: Option<String>,
    lookup: Vec<u8>,
}

pub(super) const UNASSIGNED_GROUP: &str = "API Key is not assigned to any group and cannot be used. Please contact the administrator to assign it to a group.";

pub(super) async fn fingerprint_key(
    mut tx: sqlx::Transaction<'static, sqlx::Sqlite>,
    owner: &str,
    key: &str,
    group: &str,
    now: DateTime<Utc>,
    zone: chrono_tz::Tz,
) -> Result<Authorized> {
    let mut row: Record = sqlx::query_as(key_record_query!("?1", "k.id=?2 AND k.user_id=?3"))
        .bind(group)
        .bind(key)
        .bind(owner)
        .fetch_one(&mut *tx)
        .await?;
    row.group_id = Some(group.to_owned());
    // The caller rechecks key status, quota, expiry and membership for this account in this transaction.
    row.authorize_owner_and_group()?;
    let policy: Policy = serde_json::from_str(&row.policy)?;
    row.admit(&mut tx, &policy, now, zone, true).await?;
    Ok(Authorized {
        tx,
        row,
        policy,
        now,
        zone,
        subscription_id: None,
        lookup: Vec::new(),
        client_ip: None,
    })
}

pub(super) async fn authorize(
    gateway: &Gateway,
    key: &str,
    peer: Option<IpAddr>,
    billing: bool,
    writable: bool,
) -> Result<Authorized> {
    authorize_with_attempt(
        gateway,
        key,
        peer,
        Admission::for_charge(billing),
        writable,
        None,
        None,
    )
    .await
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Admission {
    Read,
    Charge,
    BillingInfo,
}
impl Admission {
    pub(super) fn for_charge(billing: bool) -> Self {
        if billing { Self::Charge } else { Self::Read }
    }
}
pub(super) async fn authorize_with_attempt(
    gateway: &Gateway,
    key: &str,
    peer: Option<IpAddr>,
    admission: Admission,
    mut writable: bool,
    mut lookup_slot: Option<tokio::sync::SemaphorePermit<'_>>,
    mut attempt: Option<(
        &mut Option<super::error_events::Attempt>,
        super::error_events::Endpoint,
    )>,
) -> Result<Authorized> {
    let store = &gateway.store;
    let lookup = crypto::digest(&store.1, b"credential", key.as_bytes());
    loop {
        let mut tx = if writable {
            store.0.begin_with("BEGIN IMMEDIATE").await?
        } else {
            store.0.begin().await?
        };
        let now: DateTime<Utc> = SystemTime::now().into();
        let row: Record = sqlx::query_as(LOOKUP)
            .bind(&lookup)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(Error::invalid)?;
        drop(lookup_slot.take());
        if crypto::unwrap(&store.1, &row.user_id, &row.id, &row.envelope)
            .map_err(|_| Error::storage())?
            != key
        {
            return Err(Error::storage());
        }
        let policy: Policy = serde_json::from_str(&row.policy)?;
        row.authorize(peer, &policy)
            .map_err(|e| row.identify_rejection(e))?;
        if let Some((dest, endpoint)) = attempt.take() {
            let mut event = super::error_events::Attempt::new(&row, peer, endpoint);
            event.key_prefix = key
                .get(..8)
                .filter(|p| {
                    key.len() > 8
                        && p.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                })
                .map(str::to_owned);
            *dest = Some(event);
        }
        if admission == Admission::Charge {
            match row
                .admit(&mut tx, &policy, now, gateway.zone, writable)
                .await
            {
                Ok(true) => (),
                Ok(false) => {
                    tx.rollback().await?;
                    writable = true;
                    continue;
                }
                Err(e) => {
                    if writable && e.1 == "USAGE_LIMIT_EXCEEDED" {
                        tx.commit().await?;
                    }
                    return Err(e);
                }
            }
        }
        if admission != Admission::BillingInfo && row.group_id.is_none() && !row.ungrouped {
            tx.commit().await?;
            return Err(row.identify_rejection(Error::new(
                403,
                "permission_error",
                UNASSIGNED_GROUP,
            )));
        }
        return Ok(Authorized {
            tx,
            row,
            policy,
            now,
            zone: gateway.zone,
            lookup,
            client_ip: peer,
            subscription_id: None,
        });
    }
}

pub(super) async fn lookup(gateway: &Gateway, mut auth: Authorized, query: &str) -> Result<Value> {
    let Authorized {
        tx,
        row,
        policy,
        now,
        ..
    } = &mut auth;
    let result = {
        let params = crate::usage_history::ListParams::parse(query);
        match crate::usage_history::parse_days(params.raw("days")) {
            None => Err(Error::new(
                400,
                "invalid_request_error",
                "Invalid days, allowed range is 1-90",
            )),
            Some(days) => {
                let mut result = details(tx, row, policy, *now, gateway.store.8.simple_mode).await;
                if let Ok(body) = &mut result {
                    crate::usage_history::attach_key_charts(
                        tx,
                        (&row.user_id, &row.id),
                        &params,
                        days,
                        *now,
                        gateway.zone,
                        body,
                    )
                    .await;
                }
                result
            }
        }
    };
    auth.finish(gateway).await?;
    result
}
impl Authorized {
    // Project the authorized Key onto the billing group chosen in this same writer transaction.
    // Each subsequent scheduling attempt authenticates the original Key again.
    pub(super) async fn select_billing_group(
        &mut self,
        gateway: &Gateway,
        platform: &str,
        group: String,
        subscription: Option<String>,
    ) -> Result<()> {
        let switched_to_wallet = self.subscription_id.is_some() && subscription.is_none();
        let mut row: Record = sqlx::query_as(key_record_query!("?1", "k.id=?2 AND k.user_id=?3"))
            .bind(&group)
            .bind(&self.row.id)
            .bind(&self.row.user_id)
            .fetch_one(&mut *self.tx)
            .await?;
        row.group_id = Some(group);
        self.row = row;
        self.subscription_id = subscription;
        if switched_to_wallet {
            // Subscription admission skipped the wallet balance and provider quota checks.
            super::eligibility::recheck(self, gateway.dispatch.reserve, platform, gateway.zone)
                .await?;
        }
        Ok(())
    }
    pub(super) async fn remaining_user_capacity(&mut self) -> Result<i64> {
        Ok(crate::load::remaining_user_slots(
            &mut self.tx,
            &self.row.user_id,
            self.row.owner_concurrency,
            self.now,
        )
        .await?)
    }
    pub(super) async fn finish(self, gateway: &Gateway) -> Result<()> {
        let Self {
            tx,
            row,
            lookup,
            now,
            ..
        } = self;
        tx.commit().await?;
        // Skip the SQLite writer entirely for recent reads. Comparing the observed value
        // (including NULL) prevents a slower reader from overwriting a newer timestamp.
        if row.last_used_at.as_ref().is_none_or(|s| {
            DateTime::parse_from_rfc3339(s)
                .is_ok_and(|previous| now.signed_duration_since(previous).num_seconds() >= 30)
        }) {
            let _ = sqlx::query("UPDATE personal_keys SET last_used_at=? WHERE id=? AND lookup=? AND deleted_at IS NULL AND last_used_at IS ?")
            .bind(now.to_rfc3339_opts(SecondsFormat::Micros,true))
            .bind(&row.id).bind(&lookup).bind(&row.last_used_at).execute(&gateway.store.0).await;
        }
        Ok(())
    }
}

pub(super) async fn wallet(db: &mut SqliteConnection, owner: &str) -> Result<Balances> {
    Ok(sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance,total_recharged FROM wallet_balances WHERE user_id=?").bind(owner).fetch_one(db).await?)
}

fn units(raw: &str, scale: u32) -> Result<i128> {
    point_units(raw, scale).map_err(|_| Error::storage())
}
pub(super) fn limit(value: Option<&serde_json::Number>) -> Result<i128> {
    value.map_or(Ok(0), |n| {
        crate::groups::key_limit_units(n.as_str()).ok_or_else(Error::storage)
    })
}

async fn details(
    db: &mut SqliteConnection,
    row: &Record,
    policy: &Policy,
    now: DateTime<Utc>,
    simple_mode: bool,
) -> Result<Value> {
    let quota = limit(policy.quota.as_ref())?;
    let windows = [
        ("5h", limit(policy.rate_limit_5h.as_ref())?),
        ("1d", limit(policy.rate_limit_1d.as_ref())?),
        ("7d", limit(policy.rate_limit_7d.as_ref())?),
    ];
    if quota > 0 || windows.iter().any(|(_, n)| *n > 0) {
        let mut result = json!({"mode":"quota_limited","isValid":true,"status":row.status});
        let mut meters = json!({});
        row.meters
            .write_dto(&mut meters, now)
            .map_err(|_| Error::storage())?;
        if quota > 0 {
            let used = units(&row.meters.quota_used, 8)?;
            let remaining = point_number((quota - used).max(0), 8);
            result["quota"] = json!({"limit":point_number(quota,8),"used":meters["quota_used"],"remaining":remaining,"unit":"points"});
            result["remaining"] = json!(remaining);
            result["unit"] = json!("points");
        }
        let mut rates = Vec::new();
        for (window, cap) in windows.into_iter().filter(|(_, n)| *n > 0) {
            let used = &meters[format!("usage_{window}")];
            let remaining = cap - units(used.as_number().ok_or_else(Error::storage)?.as_str(), 8)?;
            let mut rate = json!({"window":window,"limit":point_number(cap,8),"used":used,"remaining":point_number(remaining.max(0),8),"window_start":meters[format!("window_{window}_start")]});
            if let Some(end) = meters.get(format!("reset_{window}_at")) {
                rate["reset_at"] = end.clone();
            }
            rates.push(rate);
        }
        if !rates.is_empty() {
            result["rate_limits"] = json!(rates);
        }
        if let Some(end) = &row.expires_at {
            let d = DateTime::parse_from_rfc3339(end).map_err(|_| Error::storage())?;
            result["expires_at"] = json!(end);
            result["days_until_expiry"] = json!((d.to_utc() - now).num_days().max(0));
        }
        return Ok(result);
    }
    if row.group_type.as_deref() == Some("subscription") {
        return subscription(db, row, now, simple_mode).await;
    }
    let wallet = wallet(db, &row.user_id).await?;
    let balance = &wallet.summary().ok_or_else(Error::storage)?["available_balance"];
    Ok(
        json!({"mode":"unrestricted","isValid":true,"planName":"钱包余额","remaining":balance,"balance":balance,"unit":"points"}),
    )
}

#[derive(sqlx::FromRow)]
struct Subscription {
    daily_usage: String,
    weekly_usage: String,
    monthly_usage: String,
    weekly_window_start_us: Option<i64>,
    expires_at_us: i64,
}
fn timestamp(us: i64) -> Result<String> {
    Ok(DateTime::from_timestamp_micros(us)
        .ok_or_else(Error::storage)?
        .to_rfc3339_opts(SecondsFormat::AutoSi, true))
}
async fn subscription(
    db: &mut SqliteConnection,
    row: &Record,
    now: DateTime<Utc>,
    simple_mode: bool,
) -> Result<Value> {
    let mut result =
        json!({"mode":"unrestricted","isValid":true,"planName":row.group_name,"unit":"points"});
    if simple_mode {
        return Ok(result);
    }
    let Some(sub):Option<Subscription>=sqlx::query_as("SELECT daily_usage,weekly_usage,monthly_usage,weekly_window_start_us,expires_at_us FROM user_subscriptions WHERE user_id=? AND group_id=? AND status='active' AND deleted_at IS NULL AND expires_at_us>?").bind(&row.user_id).bind(&row.group_id).bind(now.timestamp_micros()).fetch_optional(db).await? else{return Ok(result)};
    let config: Value =
        serde_json::from_str(row.group_config.as_deref().ok_or_else(Error::storage)?)?;
    let mut detail = json!({"weekly_window_start":sub.weekly_window_start_us.map(timestamp).transpose()?,"expires_at":timestamp(sub.expires_at_us)?});
    let mut remaining = None::<i128>;
    for (w, raw) in [
        ("daily", sub.daily_usage),
        ("weekly", sub.weekly_usage),
        ("monthly", sub.monthly_usage),
    ] {
        let cap = &config[format!("{w}_limit_usd")];
        let used = units(&raw, 10)?;
        if used < 0 {
            return Err(Error::storage());
        }
        if !cap.is_null() {
            let n = units(cap.as_number().ok_or_else(Error::storage)?.as_str(), 8)?;
            if n > 0 {
                let left = (n * 100 - used).max(0);
                remaining = Some(remaining.map_or(left, |v| v.min(left)));
            }
        }
        for alias in ["usd", "points"] {
            detail[format!("{w}_usage_{alias}")] = json!(point_number(used, 10));
            detail[format!("{w}_limit_{alias}")] = cap.clone();
        }
    }
    result["remaining"] = remaining.map_or(json!(-1), |v| json!(point_number(v, 10)));
    result["subscription"] = detail;
    Ok(result)
}

#[cfg(test)]
mod group_tier_tests {
    use super::{super::ServiceTier, GroupTiers};

    #[test]
    fn forced_ultrafast_depends_on_transport_and_resolved_model() {
        let group = GroupTiers {
            force_openai_fast: true,
            force_openai_ultrafast: true,
            free_openai_fast: false,
            model_pricing: None,
        };
        for model in ["vendor/GPT62_ASTRA_high", "gpt-6", "gpt-6.1-sol-2026-01-01"] {
            assert_eq!(group.forced(model, true), Some(ServiceTier::Ultrafast));
            assert_eq!(group.forced(model, false), Some(ServiceTier::Priority));
        }
        for model in ["gpt-4.1-mini", "gpt-6.1-terra", "gpt-6-luna"] {
            assert_eq!(group.forced(model, true), Some(ServiceTier::Priority));
        }
    }
}
