mod admin;
mod admin_config;
pub(crate) use admin_config::{DisplayPrice, matched as matched_price};
pub(crate) use admin_config::{Dispatch as MessagesDispatch, Pricing as ModelPricing, UnitPrices};
pub(crate) use repo::available_channel_groups;
mod candidates;
mod delete;
mod dto;
pub(crate) use dto::{video_family, video_resolution};
mod discount_window;
mod duplicate;
mod dynamic_usage;
const RETIRED_GROUP_FIELDS: &[&str] = &[
    "max_reasoning_effort",
    "max_reasoning_effort_over_limit",
    "reasoning_effort_mappings",
    "codex_models_manifest_config",
    "long_context_pricing_enabled",
    "require_oauth_only",
    "require_privacy_set",
    "image_count_billing",
    "image_rate_independent",
    "image_rate_multiplier",
    "image_price_1k",
    "image_price_2k",
    "image_price_4k",
    "web_search_price_per_call",
    "model_pricing",
    "profit_control_enabled",
    "profit_min_margin",
    "profit_safety_buffer",
];

fn remove_retired_fields(config: &mut Value) -> Result<()> {
    let fields = config.as_object_mut().ok_or(Error::Data)?;
    for key in RETIRED_GROUP_FIELDS {
        fields.remove(*key);
    }
    Ok(())
}

pub(crate) fn basic_text_config(cfg: &serde_json::Map<String, Value>) -> bool {
    static DEFAULTS: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        let defaults: dto::Config = serde_json::from_value(json!({})).expect("group defaults");
        serde_json::to_value(defaults).expect("serializable defaults")
    });
    cfg.iter().all(|(k, v)| match k.as_str() {
        "dynamic_rate_rules" | "rpm_limit" | "daily_limit_usd" | "weekly_limit_usd"
        | "monthly_limit_usd" | "color" => true,
        // Older groups can still carry these keys until their next edit.
        key if RETIRED_GROUP_FIELDS.contains(&key) => true,
        // Live admission and per-minute pricing apply only to realtime sessions.
        "allow_live" => v.is_boolean(),
        "audio_realtime_price_per_min" => {
            v.is_null()
                || v.as_number()
                    .is_some_and(|n| fixed::units(n.as_str(), 8).is_ok_and(|price| price >= 0))
        }
        _ => DEFAULTS.get(k) == Some(v),
    })
}
/// Return the replacement only when the group changes the supplied model.
pub(crate) fn forwarded_model<'a>(
    rules: &'a std::collections::BTreeMap<String, String>,
    source: &str,
) -> Option<&'a str> {
    let name = source.trim();
    if name.is_empty() {
        return None;
    }
    crate::accounts::dispatch::mapped(rules, name).filter(|target| *target != source)
}

#[cfg(test)]
#[test]
fn group_forwarding_requires_a_name_and_rewrites_at_most_once() {
    let rules = [
        ("*".into(), "fallback".into()),
        ("alias-*".into(), "family".into()),
        ("alias-one".into(), "exact".into()),
        ("exact".into(), "exact".into()),
    ]
    .into();
    for (source, target) in [
        ("", None),
        ("   ", None),
        ("exact", None),
        (" exact ", Some("exact")),
        (" alias-one ", Some("exact")),
        ("alias-two", Some("family")),
        ("other", Some("fallback")),
    ] {
        assert_eq!(forwarded_model(&rules, source), target);
    }
}

mod fixed;
pub(crate) use fixed::{number as point_number, units as point_units, wide_units};
mod live_capability;
pub(crate) use live_capability::unavailable_reason as live_unavailable_reason;
mod locale;
mod reasoning;
pub(crate) use reasoning::effort as normalized_effort;
mod overrides;
mod rates;
pub(crate) use rates::{FrozenDiscount, Profile as RateProfile, profile as rate_profile};
pub(crate) async fn message_rate(
    db: &mut sqlx::SqliteConnection,
    user: &str,
    group: Option<&str>,
    now: chrono::DateTime<chrono_tz::Tz>,
) -> Result<(i64, Option<FrozenDiscount>)> {
    message_rate_for_model(db, user, group, now, "").await
}

pub(crate) async fn message_rate_for_model(
    db: &mut sqlx::SqliteConnection,
    user: &str,
    group: Option<&str>,
    now: chrono::DateTime<chrono_tz::Tz>,
    requested_model: &str,
) -> Result<(i64, Option<FrozenDiscount>)> {
    let Some(group) = group else {
        return Ok((100_000_000, None));
    };
    let profile = rates::profile(db, user, now).await?;
    let plan = rate_plan_for_profile(
        db,
        user,
        group,
        now.to_utc(),
        false,
        &profile,
        RateModel::Final(requested_model),
    )
    .await?;
    Ok((plan.base_e8, plan.discount))
}

pub(crate) use rates::Discounts;
pub(crate) struct RatePlan {
    pub eligible: std::sync::Arc<Discounts>,
    pub group_e4: i64,
    pub base_e8: i64,
    pub discount: Option<FrozenDiscount>,
}

impl RatePlan {
    pub(crate) fn applied_base_e8(&self) -> i64 {
        self.discount
            .as_ref()
            .and_then(|d| d.dynamic_base_e8)
            .unwrap_or(self.base_e8)
    }
    pub(crate) fn effective_e12(&self) -> i128 {
        i128::from(self.applied_base_e8())
            * self
                .discount
                .as_ref()
                .map_or(10000, |rule| rule.coefficient)
    }
}

pub(crate) async fn rate_plan(
    db: &mut sqlx::SqliteConnection,
    user: &str,
    group: &str,
    now: chrono::DateTime<chrono_tz::Tz>,
    inspect_free_group: bool,
) -> Result<RatePlan> {
    let profile = rates::profile(db, user, now).await?;
    rate_plan_for_profile(
        db,
        user,
        group,
        now.to_utc(),
        inspect_free_group,
        &profile,
        RateModel::Final(""),
    )
    .await
}

// Before dispatch the chosen account may change the billing model. Once the
// target is known only that scope and the group default need quota lookups.
pub(crate) enum RateModel<'a> {
    Pending(&'a str),
    Final(&'a str),
}

pub(crate) async fn rate_plan_for_profile(
    db: &mut sqlx::SqliteConnection,
    user: &str,
    group: &str,
    now: chrono::DateTime<chrono::Utc>,
    inspect_free_group: bool,
    profile: &RateProfile,
    model: RateModel<'_>,
) -> Result<RatePlan> {
    let (requested_model, scope) = match model {
        RateModel::Pending(m) => (m, None),
        RateModel::Final(m) => (m, Some(m.trim())),
    };
    let (group_e4, raw): (i64, String) = sqlx::query_as(
        "SELECT rate_units,coalesce(json_extract(config,'$.dynamic_rate_rules'),'[]') FROM groups WHERE id=?",
    ).bind(group).fetch_one(&mut *db).await?;
    let rules: Vec<dto::Discount> = serde_json::from_str(&raw)?;
    let base_e8 = group_e4.checked_mul(10_000).ok_or(Error::Data)?;
    let eligible = if base_e8 > 0 || inspect_free_group {
        profile
            .eligible_discounts(db, user, group, &rules, now, scope)
            .await?
    } else {
        Discounts::default()
    };
    let discount = eligible.select(requested_model).cloned();
    Ok(RatePlan {
        eligible: std::sync::Arc::new(eligible),
        group_e4,
        base_e8,
        discount,
    })
}

mod repo;
pub(crate) mod routing_ids;
mod sort;
mod update;
pub(crate) use repo::key_group;
pub(crate) use repo::member_groups;
pub(crate) use repo::subscription_groups;
pub(crate) fn account_rate(n: &serde_json::Number) -> Option<i64> {
    let u = fixed::units(n.as_str(), 4).ok()?;
    (0..=9_999_999_999).contains(&u).then_some(u as i64)
}
pub(crate) fn account_rate_number(units: i64) -> serde_json::Number {
    fixed::number(i128::from(units), 4)
}

#[cfg(feature = "legacy-postgres")]
pub fn legacy_group_display(row: &serde_json::Value) -> anyhow::Result<(i64, String)> {
    use anyhow::Context;
    let rate = row["rate_multiplier"]
        .as_number()
        .and_then(account_rate)
        .context("unsupported group rate")?;
    let mut source = row
        .as_object()
        .context("invalid group configuration")?
        .clone();
    source.retain(|_, v| !v.is_null());
    let mut config: dto::Config = serde_json::from_value(Value::Object(source))
        .context("unsupported group display configuration")?;
    // Keep the legacy discount alias effective after canonical serialization drops it.
    for d in &mut config.dynamic_rate_rules {
        d.project_legacy();
    }
    Ok((rate, serde_json::to_string(&config)?))
}

#[cfg(feature = "legacy-postgres")]
pub fn legacy_group_admin_config(row: &serde_json::Value) -> anyhow::Result<String> {
    use anyhow::Context;
    anyhow::ensure!(
        row.get("model_routing").is_some(),
        "unsupported operator group schema"
    );
    let config: admin_config::Config =
        serde_json::from_value(row.clone()).context("unsupported operator group configuration")?;
    Ok(serde_json::to_string(&config)?)
}

pub(crate) fn key_limit(n: &serde_json::Number) -> Option<serde_json::Number> {
    key_limit_units(n.as_str()).map(|n| fixed::number(n, 8))
}
pub(crate) fn key_limit_units(s: &str) -> Option<i128> {
    fixed::units(s, 8).ok().filter(|n| *n >= 0)
}

use crate::{Store, auth::Subject};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use serde_json::{Value, json};

pub(crate) fn router(store: Store, zone: chrono_tz::Tz) -> Router {
    user_router(store.clone(), zone).merge(
        Router::new()
            .route(
                "/api/v1/user/dynamic-rate-offers",
                get(move |s, u| dynamic_offers(s, u, zone)),
            )
            .merge(overrides::router())
            .route(
                "/api/v1/admin/groups/{id}/dynamic-rate-usage",
                get(dynamic_usage::read),
            )
            .route("/api/v1/admin/groups/all", get(admin::all))
            .route(
                "/api/v1/admin/groups/capacity-summary",
                get(crate::accounts::capacity::read),
            )
            .route(
                "/api/v1/admin/groups/live-capability",
                get(live_capability::read),
            )
            .route("/api/v1/admin/groups/sort-order", put(admin::sort_order))
            .route(
                "/api/v1/admin/groups/models-list-candidates",
                get(admin::models_list_candidates_for_create),
            )
            .route(
                "/api/v1/admin/groups/{id}/models-list-candidates",
                get(admin::models_list_candidates),
            )
            .route(
                "/api/v1/admin/groups/{id}",
                get(admin::detail).put(admin::update).delete(admin::delete),
            )
            .route("/api/v1/admin/groups", get(admin::list).post(admin::create))
            .route(
                "/api/v1/admin/groups/{id}/duplicate",
                axum::routing::post(admin::duplicate),
            )
            .with_state(store),
    )
}

pub(crate) fn user_router(store: Store, zone: chrono_tz::Tz) -> Router {
    Router::new()
        .route(
            "/api/v1/groups/available",
            get(move |s, u, h| available(s, u, h, zone)),
        )
        .route(
            "/api/v1/groups/rates",
            get(move |s, u| user_rates(s, u, zone)),
        )
        .with_state(store)
}
#[derive(Debug)]
pub(crate) enum Error {
    Data,
    BadSort,
    ModelSettingsChanged,
    BadId,
    GroupNotFound,
    GroupNotVisible,
    RoutesIncomplete,
    SortStorage,
    UpdateService,
    BadUpdate(&'static str),
    InvalidLocale(String),
    Policy(&'static str, &'static str),
    NameConflict,
    KeyConflict,
    RetryBackoff,
    DuplicateReceiptUnavailable,
    DuplicateWait {
        processing: bool,
        retry_after: Option<i64>,
    },
}
type Result<T> = std::result::Result<T, Error>;
use crate::store::storage_uuid;
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Data
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::Data
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, body) = match self {
            Self::KeyConflict => (
                StatusCode::CONFLICT,
                json!({"code":409,"reason":"IDEMPOTENCY_KEY_CONFLICT","message":"idempotency key reused with different payload"}),
            ),
            Self::DuplicateWait {
                processing,
                retry_after,
            } => {
                let (reason, message) = if processing {
                    (
                        "IDEMPOTENCY_IN_PROGRESS",
                        "idempotent request is still processing",
                    )
                } else {
                    (
                        "IDEMPOTENCY_RETRY_BACKOFF",
                        "idempotent request is in retry backoff window",
                    )
                };
                let mut body = json!({"code":409,"reason":reason,"message":message});
                if let Some(seconds) = retry_after {
                    body["metadata"] = json!({"retry_after":seconds.to_string()});
                }
                (StatusCode::CONFLICT, body)
            }
            Self::DuplicateReceiptUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"code":503,"reason":"IDEMPOTENCY_STORE_UNAVAILABLE","message":"idempotency store unavailable"}),
            ),
            Self::RetryBackoff => (
                StatusCode::CONFLICT,
                json!({"code":409,"reason":"IDEMPOTENCY_RETRY_BACKOFF","message":"idempotent request is in retry backoff window"}),
            ),
            Self::ModelSettingsChanged => (
                StatusCode::CONFLICT,
                json!({"code":409,"reason":"MODEL_SETTINGS_CHANGED","message":"Reload before changing model settings"}),
            ),
            Self::BadUpdate(message) => (
                StatusCode::BAD_REQUEST,
                json!({"code":400,"message":message}),
            ),
            Self::Policy(reason, message) => (
                StatusCode::BAD_REQUEST,
                json!({"code":400,"message":message,"reason":reason}),
            ),
            Self::InvalidLocale(message) => (
                StatusCode::BAD_REQUEST,
                json!({"code":400,"message":message,"reason":"INVALID_GROUP_I18N"}),
            ),
            Self::NameConflict => (
                StatusCode::CONFLICT,
                json!({"code":409,"reason":"GROUP_EXISTS","message":"group name already exists"}),
            ),
            Self::RoutesIncomplete => (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"code":503,"reason":"GROUP_ROUTES_INCOMPLETE","message":"Group route migration is incomplete"}),
            ),
            Self::Data => (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"code":503,"message":"Group data unavailable"}),
            ),
            Self::BadSort => (
                StatusCode::BAD_REQUEST,
                json!({"code":400,"message":"Invalid request: expected non-empty group sort updates"}),
            ),
            Self::BadId => (
                StatusCode::BAD_REQUEST,
                json!({"code":400,"message":"Invalid group ID"}),
            ),
            Self::GroupNotFound => (
                StatusCode::NOT_FOUND,
                json!({"code":404,"reason":"GROUP_NOT_FOUND","message":"group not found"}),
            ),
            Self::GroupNotVisible => (
                StatusCode::NOT_FOUND,
                json!({"code":404,"message":"分组不存在"}),
            ),
            Self::SortStorage | Self::UpdateService => (
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({"code":500,"message":"internal error"}),
            ),
        };
        (status, Json(body)).into_response()
    }
}
pub(crate) fn success(data: Value) -> Response {
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"code":0,"message":"success","data":data})),
    )
        .into_response()
}
async fn available(
    State(store): State<Store>,
    s: Subject,
    h: HeaderMap,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    let lang = h
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    Ok(success(repo::read(&store, &s.id, Some(lang), zone).await?))
}
async fn user_rates(
    State(store): State<Store>,
    s: Subject,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    Ok(success(repo::read(&store, &s.id, None, zone).await?))
}

async fn dynamic_offers(
    State(store): State<Store>,
    s: Subject,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    Ok(success(repo::offers(&store, &s.id, zone).await?))
}
