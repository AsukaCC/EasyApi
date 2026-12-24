use super::{Error, Result, crypto, dto::PrivateFields};
use crate::{
    Store,
    auth::{Subject, keys::Keys},
    proxies,
};
use axum::{http::HeaderMap, response::Response};
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite};
mod billing_sort;
mod memberships;
mod poll;
mod privacy_filter;
pub(super) mod scoped;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Filters {
    #[serde(skip)]
    pub(super) include_historical: bool,
    platform: String,
    #[serde(rename = "type")]
    kind: String,
    status: String,
    search: String,
    group: String,
    privacy_mode: String,
    #[serde(skip)]
    privacy_ids: Option<String>,
    #[serde(skip)]
    quota_blocked: Option<String>,
    subscription_tier: String,
    expiry_status: String,
    sort_by: String,
    sort_order: String,
    page: String,
    page_size: String,
    limit: String,
    lite: String,
}

impl Filters {
    fn push_schedulable(&self, query: &mut QueryBuilder<'_, Sqlite>) {
        if let Some(ids) = &self.quota_blocked {
            query
                .push("(d.schedulable AND a.id NOT IN (SELECT value FROM json_each(")
                .push_bind(ids.clone())
                .push(")))");
        } else {
            query.push("d.schedulable");
        }
    }

    pub(super) async fn resolve_privacy(
        &mut self,
        db: &mut sqlx::SqliteConnection,
        keys: &Keys,
        now: i64,
    ) -> Result<()> {
        // Resolve encrypted limits only when they affect filtering or ordering before pagination.
        if matches!(self.status.as_str(), "active" | "unschedulable")
            || self.sort_by.trim().eq_ignore_ascii_case("schedulable")
        {
            let instant = chrono::DateTime::from_timestamp(now, 0).ok_or(Error::Storage)?;
            let mut blocked = Vec::new();
            let mut rows = sqlx::query_as::<_, (String, Vec<u8>)>(
                "SELECT a.id,d.envelope FROM managed_upstream_accounts a
                 JOIN upstream_account_data d ON d.account_id=a.id
                 WHERE a.deleted_at IS NULL AND a.account_type='apikey' AND d.schedulable=1",
            )
            .fetch(&mut *db);
            while let Some((id, envelope)) = rows.try_next().await? {
                let fields = crypto::open(keys, &id, &envelope)?;
                if super::quota::eligibility(fields.extra.as_ref(), instant).is_none() {
                    blocked.push(id);
                }
            }
            if !blocked.is_empty() {
                self.quota_blocked = Some(json!(blocked).to_string());
            }
        }
        if self.privacy_mode.is_empty() {
            return Ok(());
        }
        let mut ids = Vec::new();
        {
            let mut query = self.select("SELECT a.id,d.envelope", now)?;
            let mut rows = query.build_query_as::<(String, Vec<u8>)>().fetch(db);
            while let Some((id, envelope)) = rows.try_next().await? {
                let fields = crypto::open(keys, &id, &envelope)?;
                let value = fields.extra.as_ref().and_then(|e| e.get("privacy_mode"));
                if privacy_filter::matches(value, &self.privacy_mode) {
                    ids.push(id);
                }
            }
        }
        self.privacy_ids = Some(serde_json::to_string(&ids).map_err(|_| Error::Storage)?);
        Ok(())
    }

    pub(super) fn normalize_query(&mut self) {
        self.privacy_mode = self.privacy_mode.trim().to_owned();
        self.subscription_tier = self.subscription_tier.trim().to_owned();
        self.search = self.search.trim().chars().take(100).collect();
    }

    pub(super) async fn bulk_ids(
        mut self,
        db: &mut sqlx::SqliteConnection,
        keys: &Keys,
    ) -> Result<Vec<String>> {
        // The bulk service uses the full search string and its default name/ID order.
        self.group = self.group.trim().to_owned();
        if !matches!(self.group.as_str(), "" | "ungrouped")
            && uuid::Uuid::parse_str(&self.group).is_err()
        {
            return Err(Error::Storage);
        }
        if !matches!(self.expiry_status.trim(), "" | "expired" | "expiring") {
            return Err(Error::ProxyFailure(
                axum::http::StatusCode::BAD_REQUEST,
                "INVALID_EXPIRY_STATUS_FILTER",
                "invalid expiry status filter",
            ));
        }
        let now = sqlx::query_scalar("SELECT unixepoch()")
            .fetch_one(&mut *db)
            .await?;
        self.resolve_privacy(db, keys, now).await?;
        let mut query = self.select("SELECT a.id", now)?;
        query.push(" ORDER BY a.name,a.id");
        Ok(query.build_query_scalar().fetch_all(db).await?)
    }

    pub(super) fn select(
        &self,
        selection: &'static str,
        now: i64,
    ) -> Result<QueryBuilder<'_, Sqlite>> {
        let mut q = QueryBuilder::new(selection);
        q.push(if self.include_historical {
            BACKUP_SOURCE
        } else {
            SOURCE
        });
        if !self.platform.is_empty() {
            q.push(" AND a.platform=").push_bind(&self.platform);
        }
        if !self.kind.is_empty() {
            q.push(" AND a.account_type=").push_bind(&self.kind);
        }
        if self.status == "cooldown" {
            q.push(" AND d.fingerprint_cooldown_until_us IS NOT NULL");
        } else if !self.status.is_empty() {
            q.push(" AND d.fingerprint_cooldown_until_us IS NULL");
        }
        match self.status.as_str() {
            status @ ("active" | "unschedulable" | "rate_limited" | "temp_unschedulable") => {
                q.push(" AND d.status='active'");
                if status == "temp_unschedulable" {
                    q.push(" AND d.temp_unschedulable_until>").push_bind(now);
                } else {
                    q.push(" AND coalesce(d.temp_unschedulable_until,0)<=")
                        .push_bind(now);
                    if status == "rate_limited" {
                        q.push(" AND d.rate_limit_reset_at>").push_bind(now);
                    } else {
                        q.push(" AND coalesce(d.rate_limit_reset_at,0)<=")
                            .push_bind(now)
                            .push(" AND ");
                        self.push_schedulable(&mut q);
                        q.push("=").push_bind(status == "active");
                    }
                }
            }
            "" | "cooldown" => (),
            s => {
                q.push(" AND d.status=").push_bind(s);
            }
        }
        if !self.search.is_empty() {
            q.push(" AND instr(lower(a.name),lower(")
                .push_bind(&self.search)
                .push("))>0");
        }
        match self.group.as_str() {
            "" => (),
            "ungrouped" => {
                q.push(" AND NOT EXISTS(SELECT 1 FROM upstream_account_groups g WHERE g.account_id=a.id)");
            }
            group => {
                let id =
                    uuid::Uuid::try_parse(group).map_err(|_| Error::Bad("invalid group filter"))?;
                q.push(" AND EXISTS(SELECT 1 FROM upstream_account_groups g WHERE g.account_id=a.id AND g.group_id=").push_bind(id.to_string()).push(")");
            }
        }
        if let Some(ids) = &self.privacy_ids {
            q.push(" AND a.id IN (SELECT value FROM json_each(")
                .push_bind(ids)
                .push("))");
        }
        match self.subscription_tier.as_str() {
            "" => (),
            "__unrecognized__" => {
                q.push(" AND (d.subscription_tier='' OR d.subscription_tier IS NULL)");
            }
            value => {
                let tier = super::tiers::normalize(value);
                q.push(" AND d.subscription_tier<>'' AND d.subscription_tier=")
                    .push_bind(tier);
            }
        }
        match self.expiry_status.trim() {
            "" => (),
            "expired" => {
                q.push(" AND d.expires_at<=").push_bind(now);
            }
            "expiring" => {
                q.push(" AND d.expires_at>")
                    .push_bind(now)
                    .push(" AND d.expires_at<=")
                    .push_bind(now + 7 * 86400);
            }
            _ => return Err(Error::Bad("invalid expiry status")),
        }
        Ok(q)
    }
}

#[derive(sqlx::FromRow)]
struct Record {
    live_slots: i64,
    session_window: Option<String>,
    subscription_tier: Option<String>,
    id: String,
    name: String,
    platform: String,
    account_type: String,
    envelope: Vec<u8>,
    proxy_id: Option<String>,
    proxy_fallback_origin_id: Option<String>,
    proxy_fallback_origin_name: Option<String>,
    proxy: Option<String>,
    proxy_auth: Option<Vec<u8>>,
    parent_account_id: Option<String>,
    parent_envelope: Option<Vec<u8>>,
    quota_dimension: String,
    priority: i64,
    concurrency: i64,
    load_factor: Option<i64>,
    last_used_us: Option<i64>,
    rate_units: i64,
    auto_pause: bool,
    expires_at: Option<i64>,
    status: String,
    schedulable: bool,
    fingerprint_cooldown_until_us: Option<i64>,
    fingerprint_cooldown_reason: Option<String>,
    retesting: bool,
    rate_limited_at: Option<i64>,
    rate_limit_reset_at: Option<i64>,
    overload_until: Option<i64>,
    temp_unschedulable_until: Option<i64>,
    created_at: String,
    updated_at: String,
}

#[derive(Default, Deserialize)]
struct SessionWindow {
    #[serde(with = "chrono::serde::ts_microseconds_option")]
    start: Option<chrono::DateTime<chrono::Utc>>,
    #[serde(with = "chrono::serde::ts_microseconds_option")]
    end: Option<chrono::DateTime<chrono::Utc>>,
    status: Option<String>,
}

impl Record {
    fn view(self, store: &Store) -> Result<Value> {
        // The backup selector bypasses this runtime projection. Never expose an
        // archived account if a future query accidentally skips the managed view.
        if self.platform != "openai" {
            return Err(Error::AccountNotFound);
        }
        let keys = &store.1;
        let concurrency = i64::from(store.2.accounts.get(&self.id)) + self.live_slots;
        let fields = crypto::open(keys, &self.id, &self.envelope)?;
        let status = fields.credential_status();
        let mut credentials = PrivateFields::public_fields(
            Some(&fields.credentials),
            super::dto::PUBLIC_CREDENTIAL_FIELDS,
        );
        if self.parent_account_id.is_none() {
            credentials.extend(
                fields
                    .credentials
                    .iter()
                    .filter(|(k, v)| {
                        super::dto::editor_policy_field(&self.account_type, k, v) == Some(true)
                    })
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
            if super::scheduling_threshold::editable(&self.platform)
                && let Some(value) = fields
                    .credentials
                    .get(super::scheduling_threshold::OVERRIDE)
                    .filter(|v| super::scheduling_threshold::visible_override(v))
            {
                credentials.insert(super::scheduling_threshold::OVERRIDE.into(), value.clone());
            }
            if let Some(value) = fields
                .credentials
                .get(super::model_forwarding::FIELD)
                .filter(|v| super::dto::model_map(v))
            {
                credentials.insert(super::model_forwarding::FIELD.into(), value.clone());
            }
            for &key in super::dto::editor_model_fields(&self.platform, &self.account_type) {
                if let Some(value) = fields
                    .credentials
                    .get(key)
                    .filter(|v| super::dto::model_map(v))
                {
                    credentials.insert(key.into(), value.clone());
                }
            }
        }
        if super::header_overrides::eligible(&self.platform, &self.account_type) {
            super::header_overrides::project(&fields.credentials, &mut credentials);
        }
        if self.account_type == "apikey"
            && let Some(value) = fields
                .credentials
                .get(super::dto::OPENAI_CAPABILITIES)
                .filter(|v| super::dto::capability_config(v))
        {
            credentials.insert(super::dto::OPENAI_CAPABILITIES.into(), value.clone());
        }
        let mut extra = PrivateFields::public_fields(
            fields.extra.as_ref(),
            &[
                "privacy_mode",
                "openai_long_context_billing_enabled",
                "allow_overages",
                super::bulk_openai::MODE,
                "upstream_billing_probe_enabled",
                "upstream_billing_rate_sync_enabled",
            ],
        );
        if matches!(
            self.account_type.as_str(),
            "apikey" | "oauth" | "setup-token"
        ) {
            super::openai_ws::project(&self.account_type, fields.extra.as_ref(), &mut extra);
        }
        if self.account_type == "apikey"
            && let Some(value) = fields
                .extra
                .as_ref()
                .and_then(|m| m.get("openai_responses_supported"))
                .and_then(Value::as_bool)
        {
            extra.insert("openai_responses_supported".into(), value.into());
        }
        if let Some(snapshot) = fields
            .extra
            .as_ref()
            .and_then(|m| m.get("upstream_billing_probe"))
            .filter(|s| matches!(s["status"].as_str(), Some("ok" | "unsupported" | "failed")))
        {
            extra.insert("upstream_billing_probe".into(), snapshot.clone());
        }
        if let Some(name) = fields
            .extra
            .as_ref()
            .and_then(|m| m.get(super::dto::REQUEST_ID_HEADER))
            .and_then(|value| super::dto::request_id_header(value).ok().flatten())
        {
            extra.insert(super::dto::REQUEST_ID_HEADER.into(), name.into());
        }
        if let Some(limits) = fields
            .extra
            .as_ref()
            .and_then(|m| m.get("model_rate_limits"))
            .and_then(Value::as_object)
        {
            let mut visible = serde_json::Map::new();
            for (model, observation) in limits {
                let mut times = serde_json::Map::new();
                for field in ["rate_limit_reset_at", "rate_limited_at"] {
                    if let Some(stamp) = observation[field].as_str()
                        && chrono::DateTime::parse_from_rfc3339(stamp).is_ok()
                    {
                        times.insert(field.to_string(), stamp.into());
                    }
                }
                if times.contains_key("rate_limit_reset_at") {
                    visible.insert(model.clone(), times.into());
                }
            }
            extra.insert("model_rate_limits".to_owned(), visible.into());
        }
        if let Some(snapshot) = fields
            .extra
            .as_ref()
            .and_then(|values| values.get("model_fingerprint"))
            .and_then(super::fingerprint::list_snapshot)
        {
            extra.insert("model_fingerprint".into(), snapshot);
        }
        let mut proxy: Option<Value> = self
            .proxy
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| Error::Storage)?;
        if let (Some(p), Some(id), Some(auth)) = (
            proxy.as_mut(),
            self.proxy_id.as_deref(),
            self.proxy_auth.as_deref(),
        ) {
            p["username"] = proxies::username(keys, id, auth)?.into();
        }
        let last_used_at = self
            .last_used_us
            .map(|us| chrono::DateTime::from_timestamp_micros(us).ok_or(Error::Storage))
            .transpose()?;
        let mut v = json!({"id":self.id,"name":self.name,"notes":fields.notes,"platform":self.platform,"type":self.account_type,"credentials":credentials,"extra":extra,"proxy_id":self.proxy_id,"proxy":proxy,"priority":self.priority,"concurrency":self.concurrency,"rate_multiplier":crate::groups::account_rate_number(self.rate_units),"auto_pause_on_expired":self.auto_pause,"expires_at":self.expires_at,"status":self.status,"schedulable":self.schedulable,"created_at":self.created_at,"updated_at":self.updated_at,"last_used_at":last_used_at});
        if let Some(until) = self.fingerprint_cooldown_until_us {
            v["schedulable"] = false.into();
            v["fingerprint_cooldown"] = json!({
                "until": chrono::DateTime::from_timestamp_micros(until).ok_or(Error::Storage)?,
                "reason": self.fingerprint_cooldown_reason,
                "retesting": self.retesting,
            });
        }
        if let Some(factor) = self.load_factor {
            v["load_factor"] = factor.into();
        }
        v["current_concurrency"] = concurrency.into();
        let window: SessionWindow = self
            .session_window
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| Error::Storage)?
            .unwrap_or_default();
        v["session_window_start"] = json!(window.start);
        v["session_window_end"] = json!(window.end);
        v["session_window_status"] = window.status.unwrap_or_default().into();
        if self.account_type == "apikey"
            && let Some(extra) = fields.extra.as_ref()
        {
            super::quota::project(extra, &mut v, std::time::SystemTime::now().into());
        }
        if let Some(parent) = self.parent_account_id {
            if self.quota_dimension == "spark" {
                for key in super::shadow::MODEL_FIELDS {
                    if let Some(mapping) = fields.credentials.get(key).filter(|v| !v.is_null()) {
                        v["credentials"][key] = mapping.clone();
                    }
                }
            }
            if let Some(fields) = self
                .parent_envelope
                .as_deref()
                .and_then(|sealed| crypto::open(keys, &parent, sealed).ok())
            {
                for (key, target) in [
                    ("email", "parent_email"),
                    ("plan_type", "parent_plan_type"),
                    ("subscription_expires_at", "parent_subscription_expires_at"),
                    ("chatgpt_account_id", "parent_chatgpt_account_id"),
                ] {
                    match fields.credentials.get(key) {
                        Some(Value::String(s)) if !s.is_empty() => v[target] = json!(s),
                        Some(Value::Number(n)) => v[target] = n.to_string().into(),
                        _ => {}
                    }
                }
                if let Some(mode) = fields
                    .extra
                    .as_ref()
                    .and_then(|extra| extra.get("privacy_mode"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    v["parent_privacy_mode"] = mode.into();
                }
            }
            v["parent_account_id"] = parent.into();
        }
        v["subscription_tier"] = self.subscription_tier.unwrap_or_default().into();
        v["error_message"] = fields.error_message.into();
        v["temp_unschedulable_reason"] = fields.temp_unschedulable_reason.into();
        v["quota_dimension"] = self.quota_dimension.into();
        v["proxy_fallback_origin_id"] = json!(self.proxy_fallback_origin_id);
        if let Some(name) = self.proxy_fallback_origin_name {
            v["proxy_fallback_origin_name"] = name.into();
        }
        if !status.is_empty() {
            v["credentials_status"] = status.into();
        }
        for (key, value) in [
            ("rate_limited_at", self.rate_limited_at),
            ("rate_limit_reset_at", self.rate_limit_reset_at),
            ("overload_until", self.overload_until),
            ("temp_unschedulable_until", self.temp_unschedulable_until),
        ] {
            let time = value
                .map(|ts| chrono::DateTime::from_timestamp(ts, 0).ok_or(Error::Storage))
                .transpose()?;
            v[key] = json!(time);
        }
        Ok(v)
    }
}

const SELECT:&str="SELECT coalesce((SELECT occupied FROM live_bound_account_load WHERE account_id=a.id),0) live_slots,d.subscription_tier,a.id,a.name,a.platform,a.account_type,a.proxy_id,p.auth_sealed proxy_auth,a.parent_account_id,a.quota_dimension,a.proxy_fallback_origin_id,(SELECT name FROM current_upstream_proxies WHERE id=a.proxy_fallback_origin_id) proxy_fallback_origin_name,d.envelope,d.priority,d.concurrency,d.load_factor,d.last_used_us,d.rate_units,d.auto_pause,d.expires_at,d.status,d.schedulable,d.fingerprint_cooldown_until_us,d.fingerprint_cooldown_reason,d.fingerprint_retest_id IS NOT NULL AS retesting,d.rate_limited_at,d.rate_limit_reset_at,d.overload_until,d.temp_unschedulable_until,d.created_at,d.updated_at,
  (SELECT json_object('start',w.start_us,'end',w.end_us,'status',w.status)
   FROM current_account_session_windows w WHERE w.account_id=a.id) session_window,
  (SELECT pd.envelope FROM managed_upstream_accounts parent JOIN upstream_account_data pd ON pd.account_id=parent.id
    WHERE parent.id=a.parent_account_id AND parent.deleted_at IS NULL) parent_envelope,
  CASE WHEN p.id IS NOT NULL THEN json_object('id',p.id,'name',p.name,'host',p.host,'port',p.port,'protocol',p.protocol,'status',p.status,
    'expires_at',strftime('%Y-%m-%dT%H:%M:%SZ',p.expires_at,'unixepoch'),'expiry_warn_days',p.expiry_warn_days,
    'backup_proxy_id',p.backup_proxy_id,'fallback_mode',p.fallback_mode,'created_at',p.created_at,'updated_at',p.updated_at) END proxy";

const SOURCE: &str = " FROM managed_upstream_accounts a JOIN upstream_account_data d ON a.id=d.account_id LEFT JOIN current_upstream_proxies p ON p.id=a.proxy_id WHERE a.deleted_at IS NULL";
const BACKUP_SOURCE: &str = " FROM upstream_accounts a JOIN upstream_account_data d ON a.id=d.account_id LEFT JOIN current_upstream_proxies p ON p.id=a.proxy_id WHERE a.deleted_at IS NULL";

#[derive(sqlx::FromRow)]
struct LinkedAccount {
    id: String,
    name: String,
    platform: String,
    account_type: String,
    envelope: Option<Vec<u8>>,
}

/// Read only the selected proxy's accounts; the notes live in the sealed account data.
pub(crate) async fn linked_to_proxy(store: &Store, who: &Subject, proxy: &str) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    proxies::admin(&mut tx, who).await?;
    let rows = sqlx::query_as::<_, LinkedAccount>(
        "SELECT a.id,a.name,a.platform,a.account_type,d.envelope FROM managed_upstream_accounts a
         LEFT JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.proxy_id=? AND a.deleted_at IS NULL ORDER BY a.id DESC",
    )
    .bind(proxy)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let fields = crypto::open(
            &store.1,
            &r.id,
            r.envelope.as_deref().ok_or(Error::Storage)?,
        )?;
        let mut item = json!({"id":r.id,"name":r.name,"platform":r.platform,"type":r.account_type});
        if let Some(notes) = fields.notes {
            item["notes"] = Value::String(notes);
        }
        items.push(item);
    }
    Ok(Value::Array(items))
}

pub(super) async fn detail(
    db: &mut sqlx::SqliteConnection,
    store: &Store,
    id: &str,
) -> Result<Value> {
    let sql = format!("{SELECT}{SOURCE} AND a.id=?");
    let Some(row) = sqlx::query_as::<_, Record>(&sql)
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
    else {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE id=? AND deleted_at IS NULL)",
        )
        .bind(id)
        .fetch_one(db)
        .await?;
        return Err(if exists {
            Error::Storage
        } else {
            Error::AccountNotFound
        });
    };
    let mut item = row.view(store)?;
    memberships::attach(db, std::slice::from_mut(&mut item)).await?;
    Ok(item)
}

pub(super) async fn read_policy(
    db: &mut sqlx::SqliteConnection,
    actor: &super::AdminCredential,
    permission: super::ScopedPermission,
) -> axum::response::Result<Option<crate::settings::ScopedKeyPolicy>> {
    Ok(actor.policy_on(db, permission).await?.1)
}

pub(super) async fn read(
    store: &Store,
    tx: &mut sqlx::SqliteConnection,
    mut q: Filters,
    headers: &HeaderMap,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    let now: i64 = sqlx::query_scalar("SELECT unixepoch()")
        .fetch_one(&mut *tx)
        .await?;
    q.normalize_query();
    q.resolve_privacy(&mut *tx, &store.1, now).await?;
    let num = |s: &str| s.parse::<i64>().ok().filter(|n| *n > 0);
    let size = num(if q.page_size.is_empty() {
        &q.limit
    } else {
        &q.page_size
    })
    .filter(|n| *n <= 1000)
    .unwrap_or(20);
    let page = num(&q.page).unwrap_or(1).min(i64::MAX / size);
    let total: i64 = q
        .select("SELECT count(*)", now)?
        .build_query_scalar()
        .fetch_one(&mut *tx)
        .await?;
    let mut query = q
        .ordered(
            SELECT,
            &mut *tx,
            &store.1,
            now,
            Some(((page - 1) * size, size)),
        )
        .await?;
    let rows: Vec<Record> = query.build_query_as().fetch_all(&mut *tx).await?;
    let mut items = rows
        .into_iter()
        .map(|r| r.view(store))
        .collect::<Result<Vec<_>>>()?;
    memberships::attach(tx, &mut items).await?;
    crate::usage_history::attach_window_costs(&mut *tx, &mut items, zone).await;
    let data = json!({"items":items,"total":total,"page":page,"page_size":size,"pages":((total+size-1)/size).max(1)});
    poll::response(&q, data, headers)
}

impl Filters {
    pub(super) async fn ordered(
        &self,
        selection: &'static str,
        db: &mut sqlx::SqliteConnection,
        keys: &Keys,
        now: i64,
        page: Option<(i64, i64)>,
    ) -> Result<QueryBuilder<'_, Sqlite>> {
        if self
            .sort_by
            .trim()
            .eq_ignore_ascii_case("upstream_billing_rate")
        {
            let ids = billing_sort::ids(self, db, keys, now).await?;
            let selected = if let Some((offset, size)) = page {
                ids.get(offset as usize..)
                    .unwrap_or(&[])
                    .iter()
                    .take(size as usize)
                    .collect::<Vec<_>>()
            } else {
                ids.iter().collect()
            };
            let mut query = QueryBuilder::new(selection);
            query.push(" FROM json_each(").push_bind(json!(selected).to_string())
                .push(") sel JOIN upstream_accounts a ON a.id=sel.value JOIN upstream_account_data d ON d.account_id=a.id LEFT JOIN current_upstream_proxies p ON p.id=a.proxy_id ORDER BY sel.key");
            return Ok(query);
        }
        let mut query = self.select(selection, now)?;
        let field = match self.sort_by.trim().to_ascii_lowercase().as_str() {
            "id" => "a.id",
            "status" => "d.status",
            "priority" => "d.priority",
            "schedulable" => "d.schedulable",
            "rate_multiplier" => "d.rate_units",
            "created_at" => "d.created_at COLLATE directory_time",
            "expires_at" => "d.expires_at",
            "last_used_at" => "d.last_used_us",
            _ => "a.name",
        };
        let (order, nulls) = if self.sort_order.trim().eq_ignore_ascii_case("desc") {
            (" DESC", " NULLS FIRST")
        } else {
            (" ASC", " NULLS LAST")
        };
        query.push(" ORDER BY ");
        if field == "d.schedulable" {
            query.push("d.fingerprint_cooldown_until_us IS NULL AND ");
            self.push_schedulable(&mut query);
        } else {
            query.push(field);
        }
        query.push(order).push(nulls).push(", a.id").push(order);
        if let Some((offset, size)) = page {
            query
                .push(" LIMIT ")
                .push_bind(size)
                .push(" OFFSET ")
                .push_bind(offset);
        }
        Ok(query)
    }
}
