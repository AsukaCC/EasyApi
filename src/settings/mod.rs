mod auth_sources;
pub(crate) mod available_channels;
pub(crate) mod beta;
pub(crate) mod captcha;
pub(crate) mod channel_monitor;
pub(crate) mod claude_versions;
mod codex_restrictions;
pub(crate) mod codex_versions;
pub(crate) mod fast_policy;
mod forwarded_ip;
pub(crate) mod grok;
mod login_agreement;
mod model_fallback;
pub(crate) mod model_plaza;
pub(crate) mod ops;
mod platform;
pub(crate) mod scheduler_weights;
pub(crate) mod scheduling_thresholds;
pub(crate) use forwarded_ip::reported_ip;
pub(crate) mod dingtalk;
mod email_oauth;
pub(crate) mod error_rules;
pub(crate) mod oidc;
pub(crate) mod wechat_connect;
pub(crate) use email_oauth::Effective as EmailOAuthSettings;
pub(crate) mod mail_history;
mod mail_templates;
pub(crate) use mail_templates::balance_low_message;
pub(crate) use mail_templates::notice_verification;
pub(crate) use mail_templates::notification_message;
pub(crate) mod cooldown;
mod creation_policy;
pub(crate) mod data_management;
mod global_admin_key;
pub(crate) mod object_storage;
pub(crate) mod prompt_audit;
pub(crate) mod rate;
pub(crate) mod rectifier;
mod registration;
mod rewards;
pub(crate) mod risk_control;
mod scoped_keys;
#[cfg(feature = "legacy-postgres")]
mod security_import;
pub(crate) mod signup_defaults;
mod signup_quotas;
mod smtp;
pub(crate) mod stream_timeout;
pub(crate) mod system_updates;
pub(crate) mod unsubscribe;
pub(crate) mod web_search;
pub(crate) use registration::effective as effective_registration_policy;
pub(crate) use registration::read as registration_policy;
pub(crate) use registration::{affiliate, bonus_validity_days};
pub(crate) use scoped_keys::Policy as ScopedKeyPolicy;
pub use smtp::quota::run_quota_alerts;
pub(crate) use smtp::test::{deliver_code, deliver_reset};
pub(crate) use smtp::{expiry_message, test::deliver_prepared};
mod repo;
pub(crate) use repo::read_semantic_ttft;

use crate::{
    Store,
    auth::{Admin, Subject},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State, rejection::JsonRejection},
    http::{StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MAX_GUIDE_BYTES: usize = 1 << 20;
// An explicitly submitted null decodes to the upstream Go field's zero value.
fn submitted_value<'de, D, T>(value: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Some(Option::<T>::deserialize(value)?.unwrap_or_default()))
}
// Match the finite range and wire precision of the legacy float64 setting.
pub(crate) fn oauth_scheduling_rate(raw: Option<&str>) -> Option<serde_json::Number> {
    let value = raw.unwrap_or("1").trim().parse::<f64>().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    value.to_string().parse().ok()
}

fn matches_model_whitelist(patterns: &[String], model: &str) -> bool {
    patterns.is_empty()
        || patterns.iter().any(|p| {
            p == model
                || p.strip_suffix('*')
                    .is_some_and(|prefix| model.starts_with(prefix))
        })
}

// Go JSON decodes null rule fields and null elements of string slices to zero values.
fn decode_rules<R: serde::de::DeserializeOwned + Default>(value: Value) -> Option<Vec<R>> {
    if value.is_null() {
        return Some(Vec::new());
    }
    let mut obj = match value {
        Value::Object(fields) => fields,
        _ => return None,
    };
    let entries = match obj.remove("rules") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(entries)) => entries,
        _ => return None,
    };
    let mut rules = Vec::with_capacity(entries.len());
    for entry in entries {
        if entry.is_null() {
            rules.push(R::default());
            continue;
        }
        let Value::Object(mut fields) = entry else {
            return None;
        };
        fields.retain(|_, v| !v.is_null());
        for field in ["model_whitelist", "user_ids"] {
            let Some(Value::Array(patterns)) = fields.get_mut(field) else {
                continue;
            };
            for pattern in patterns.iter_mut().filter(|v| v.is_null()) {
                *pattern = Value::String(String::new());
            }
        }
        rules.push(serde_json::from_value(Value::Object(fields)).ok()?);
    }
    Some(rules)
}
const DEFAULT_GUIDE: &str = include_str!("default-guide.md");

impl Store {
    pub const ANTHROPIC_CACHE_TTL_SETTING: &'static str = "enable_anthropic_cache_ttl_1h_injection";
    pub const ANTHROPIC_GATEWAY_KEYS: [&'static str; 6] = [
        Self::ANTHROPIC_CACHE_TTL_SETTING,
        claude_versions::MIN,
        claude_versions::MAX,
        claude_versions::CLIENT,
        claude_versions::SYNCED,
        claude_versions::AUTO_SYNC,
    ];
}

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .merge(mail_templates::routes())
        .merge(object_storage::routes())
        .merge(data_management::routes())
        .merge(risk_control::routes())
        .merge(prompt_audit::routes())
        .merge(ops::routes())
        .route(
            "/api/v1/admin/settings/rectifier",
            get(rectifier::read).put(rectifier::update),
        )
        .merge(error_rules::routes())
        .merge(global_admin_key::routes())
        .merge(web_search::routes())
        .route(
            "/api/v1/admin/settings/admin-api-keys",
            get(scoped_keys::list).post(scoped_keys::write::create),
        )
        .route(
            "/api/v1/admin/settings/admin-api-keys/{id}",
            axum::routing::delete(scoped_keys::revoke).put(scoped_keys::write::update),
        )
        .route(
            "/api/v1/admin/settings/admin-api-keys/{id}/record",
            axum::routing::delete(scoped_keys::remove),
        )
        .route(
            "/api/v1/admin/settings/admin-api-keys/{id}/rotate",
            axum::routing::post(scoped_keys::rotate),
        )
        .route(
            "/api/v1/admin/settings/codex-outbound-diagnostics",
            get(codex_versions::diagnostics),
        )
        .route("/api/v1/admin/settings", get(admin_read).put(update))
        .route(
            "/api/v1/admin/settings/stream-timeout",
            get(stream_timeout::read).put(stream_timeout::update),
        )
        .route(
            "/api/v1/admin/settings/beta-policy",
            get(beta::read).put(beta::update),
        )
        .route(
            "/api/v1/admin/settings/openai-images-oauth-unavailable-cooldown",
            get(cooldown::read_image_tool).put(cooldown::update_image_tool),
        )
        .route(
            "/api/v1/admin/settings/overload-cooldown",
            get(cooldown::read_overload).put(cooldown::update_overload),
        )
        .route(
            "/api/v1/admin/settings/rate-limit-429-cooldown",
            get(cooldown::read).put(cooldown::update),
        )
        .route(
            "/api/v1/settings/email-unsubscribe",
            get(unsubscribe::handle),
        )
        .route(
            "/api/v1/admin/settings/send-test-email",
            axum::routing::post(smtp::test::send),
        )
        .route(
            "/api/v1/admin/settings/test-smtp",
            axum::routing::post(smtp::test::handle),
        )
        .route(
            "/api/v1/settings/public",
            get(public_read).route_layer(middleware::from_fn_with_state(
                store.clone(),
                rate::public_ip,
            )),
        )
        .route(
            "/api/v1/admin/settings/panel-rate-limit",
            get(rate::read).put(rate::update),
        )
        .route("/api/v1/usage-guide", get(guide))
        // One control byte can take six bytes when escaped in JSON.
        .layer(DefaultBodyLimit::max(6 * MAX_GUIDE_BYTES + 16 * 1024))
        .layer(middleware::map_response(|mut r: Response| async move {
            r.headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            r
        }))
        .with_state(store)
}

#[derive(Serialize)]
struct PublicResponse {
    risk_control_enabled: bool,
    #[serde(flatten)]
    monitor: channel_monitor::Runtime,
    available_channels_enabled: bool,
    model_plaza_enabled: bool,
    model_plaza_require_auth: bool,
    #[serde(flatten)]
    agreement: login_agreement::Settings,
    login_agreement_revision: String,
    #[serde(flatten)]
    platform: serde_json::Map<String, Value>,
    #[serde(flatten)]
    wechat: serde_json::Map<String, Value>,
    #[serde(flatten)]
    email_oauth: serde_json::Map<String, Value>,
    affiliate_enabled: bool,
    #[serde(flatten)]
    registration: registration::Policy,
    force_email_on_third_party_signup: bool,
    #[serde(flatten)]
    captcha: captcha::Public,
    #[serde(flatten)]
    common: PublicSettings,
    dingtalk_oauth_enabled: bool,
    oidc_oauth_enabled: bool,
    oidc_oauth_provider_name: String,
}

#[derive(Serialize)]
struct PublicSettings {
    support_tickets_enabled: bool,
    support_ticket_account_enabled: bool,
    support_ticket_refund_enabled: bool,
    api_base_url: String,
    account_quota_notify_enabled: bool,
    passkey_enabled: bool,
    balance_low_notify_enabled: bool,
    balance_low_notify_threshold: f64,
    balance_low_notify_recharge_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    subscription_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    payment_enabled: Option<bool>,
    allow_user_view_error_requests: bool,
    totp_enabled: bool,
    site_name: String,
    site_subtitle: String,
    backend_mode_enabled: bool,
    usage_guide_enabled: bool,
}

#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct NotifyEmail {
    pub(crate) email: String,
    pub(crate) disabled: bool,
    pub(crate) verified: bool,
}

#[derive(Serialize)]
struct AdminSettings {
    openai_gateway_policy: serde_json::Value,
    web_search_emulation_enabled: bool,
    risk_control_enabled: bool,
    #[serde(flatten)]
    monitor: channel_monitor::Settings,
    #[serde(flatten)]
    channels: available_channels::Settings,
    #[serde(flatten)]
    plaza: model_plaza::Settings,
    #[serde(flatten)]
    agreement: login_agreement::Settings,
    #[serde(flatten)]
    platform: serde_json::Map<String, Value>,
    #[serde(flatten)]
    ops: ops::Panel,
    account_scheduling_thresholds: scheduling_thresholds::Thresholds,
    #[serde(flatten)]
    codex_versions: codex_versions::Settings,
    #[serde(flatten)]
    codex_restrictions: serde_json::Map<String, Value>,
    openai_oauth_scheduling_rate_multiplier: Option<serde_json::Number>,
    openai_low_upstream_rate_priority_enabled: bool,
    openai_advanced_scheduler_enabled: bool,
    #[serde(flatten)]
    scheduler_weights: std::collections::BTreeMap<String, String>,
    openai_advanced_scheduler_sticky_weighted_enabled: bool,
    openai_advanced_scheduler_lb_top_k: String,
    openai_advanced_scheduler_effective_lb_top_k: String,
    openai_advanced_scheduler_subscription_priority_enabled: bool,
    openai_fast_policy_settings: fast_policy::Policy,
    openai_ttft_mode: &'static str,
    #[serde(flatten)]
    model_fallback: model_fallback::Settings,
    #[serde(flatten)]
    claude_versions: claude_versions::Bounds,
    enable_anthropic_cache_ttl_1h_injection: bool,
    #[serde(flatten)]
    dingtalk: serde_json::Map<String, Value>,
    #[serde(flatten)]
    oidc: serde_json::Map<String, Value>,
    #[serde(flatten)]
    wechat: serde_json::Map<String, Value>,
    support_tickets_user_visible: bool,
    subscription_expiry_notify_enabled: bool,
    account_quota_notify_emails: Vec<NotifyEmail>,
    #[serde(flatten)]
    email_oauth: serde_json::Map<String, Value>,
    default_platform_quotas: signup_quotas::Limits,
    #[serde(flatten)]
    user_limits: registration::UserLimits,
    #[serde(flatten)]
    creation_policy: creation_policy::Settings,
    #[serde(flatten)]
    smtp: smtp::Admin,
    #[serde(flatten)]
    rewards: serde_json::Map<String, Value>,
    #[serde(flatten)]
    affiliate: registration::Affiliate,
    audit_log_retention_days: i64,
    #[serde(flatten)]
    forwarded_ip: forwarded_ip::Settings,
    bonus_balance_default_validity_days: i64,
    #[serde(flatten)]
    registration: registration::Policy,
    #[serde(flatten)]
    auth_sources: serde_json::Map<String, Value>,
    #[serde(flatten)]
    captcha: captcha::Admin,
    totp_encryption_key_configured: bool,
    passkey_configured: bool,
    passkey_rp_id: String,
    passkey_rp_origins: Vec<String>,
    frontend_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    payment_user_visible: Option<bool>,
    #[serde(flatten)]
    payment_fields: serde_json::Map<String, Value>,
    allow_ungrouped_key_scheduling: bool,
    session_binding_enabled: bool,
    step_up_enabled: bool,
    #[serde(flatten)]
    public: PublicSettings,
    usage_guide_content_md: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    #[serde(default, deserialize_with = "submitted_balance")]
    default_balance: Option<serde_json::Number>,
    #[serde(default, deserialize_with = "submitted_subscriptions")]
    default_subscriptions: Option<Value>,
    #[serde(default, deserialize_with = "submitted_value")]
    default_user_level_rule_ids: Option<Vec<String>>,
    #[serde(skip)]
    payment: crate::user_directory::payment_edit::Patch,
    risk_control_enabled: Option<bool>,
    channel_monitor_enabled: Option<bool>,
    channel_monitor_user_visible: Option<bool>,
    channel_monitor_mode: Option<String>,
    channel_monitor_default_interval_seconds: Option<i64>,
    channel_monitor_hide_throughput: Option<bool>,
    channel_monitor_show_quota: Option<bool>,
    channel_monitor_hide_user_ranking: Option<bool>,
    available_channels_enabled: Option<bool>,
    available_channels_user_visible: Option<bool>,
    model_plaza_enabled: Option<bool>,
    model_plaza_user_visible: Option<bool>,
    model_plaza_require_auth: Option<bool>,
    model_plaza_description: Option<String>,
    #[serde(default, deserialize_with = "submitted_value")]
    login_agreement_enabled: Option<bool>,
    login_agreement_mode: Option<String>,
    login_agreement_updated_at: Option<String>,
    login_agreement_documents: Option<Vec<Option<login_agreement::Document>>>,
    #[serde(skip)]
    platform: platform::Patch,
    #[serde(default, deserialize_with = "submitted_value")]
    min_codex_version: Option<String>,
    #[serde(default, deserialize_with = "submitted_value")]
    max_codex_version: Option<String>,
    #[serde(default, deserialize_with = "submitted_value")]
    codex_cli_only_blacklist: Option<String>,
    #[serde(default, deserialize_with = "submitted_value")]
    codex_cli_only_whitelist: Option<String>,
    #[serde(default, deserialize_with = "submitted_value")]
    codex_cli_only_engine_fingerprint_signals: Option<String>,
    codex_cli_only_allow_app_server_clients: Option<bool>,
    ops_monitoring_enabled: Option<bool>,
    ops_realtime_monitoring_enabled: Option<bool>,
    ops_query_mode_default: Option<String>,
    ops_metrics_interval_seconds: Option<i64>,
    account_scheduling_thresholds: Option<std::collections::BTreeMap<String, Option<i64>>>,
    #[serde(skip)]
    openai_fast_policy_settings: Option<fast_policy::Policy>,
    #[serde(default, deserialize_with = "submitted_value")]
    openai_oauth_scheduling_rate_multiplier: Option<Option<serde_json::Number>>,
    openai_low_upstream_rate_priority_enabled: Option<bool>,
    openai_advanced_scheduler_enabled: Option<bool>,
    #[serde(skip)]
    scheduler_weights: scheduler_weights::Patch,
    openai_advanced_scheduler_sticky_weighted_enabled: Option<bool>,
    openai_advanced_scheduler_lb_top_k: Option<String>,
    openai_advanced_scheduler_subscription_priority_enabled: Option<bool>,
    openai_ttft_mode: Option<String>,
    #[serde(default, deserialize_with = "submitted_value")]
    enable_model_fallback: Option<bool>,
    #[serde(default, deserialize_with = "submitted_value")]
    fallback_model_anthropic: Option<String>,
    #[serde(default, deserialize_with = "submitted_value")]
    fallback_model_openai: Option<String>,
    #[serde(default, deserialize_with = "submitted_value")]
    claude_code_client_version: Option<String>,
    claude_code_version_auto_sync_enabled: Option<bool>,
    openai_codex_client_version: Option<String>,
    openai_codex_version_auto_sync_enabled: Option<bool>,
    #[serde(default, deserialize_with = "submitted_value")]
    min_claude_code_version: Option<String>,
    #[serde(default, deserialize_with = "submitted_value")]
    max_claude_code_version: Option<String>,
    enable_anthropic_cache_ttl_1h_injection: Option<bool>,
    #[serde(skip)]
    wechat: wechat_connect::Patch,
    #[serde(skip)]
    dingtalk: dingtalk::Patch,
    #[serde(skip)]
    oidc: oidc::Patch,
    support_tickets_enabled: Option<bool>,
    support_tickets_user_visible: Option<bool>,
    support_ticket_account_enabled: Option<bool>,
    support_ticket_refund_enabled: Option<bool>,
    affiliate_rebate_rate: Option<serde_json::Number>,
    affiliate_rebate_duration_days: Option<i64>,
    affiliate_transfer_validity_days: Option<i64>,
    affiliate_admin_recharge_enabled: Option<bool>,
    affiliate_rebate_per_invitee_cap: Option<serde_json::Number>,
    #[serde(rename = "affiliate_rebate_recipient")]
    _affiliate_rebate_recipient: Option<String>,
    #[serde(rename = "affiliate_rebate_freeze_hours")]
    _affiliate_rebate_freeze_hours: Option<i64>,
    payment_enabled: Option<bool>,
    payment_user_visible: Option<bool>,
    api_base_url: Option<String>,
    subscription_expiry_notify_enabled: Option<bool>,
    account_quota_notify_enabled: Option<bool>,
    account_quota_notify_emails: Option<Vec<NotifyEmail>>,
    #[serde(skip)]
    email_oauth: email_oauth::Patch,
    smtp_host: Option<String>,
    smtp_port: Option<i64>,
    smtp_username: Option<String>,
    smtp_password: Option<String>,
    smtp_from_email: Option<String>,
    smtp_from_name: Option<String>,
    smtp_use_tls: Option<bool>,
    affiliate_inviter_binding_reward_points: Option<f64>,
    affiliate_inviter_binding_reward_validity_days: Option<i64>,
    affiliate_invitee_binding_reward_points: Option<f64>,
    affiliate_invitee_binding_reward_validity_days: Option<i64>,
    affiliate_enabled: Option<bool>,
    affiliate_user_visible: Option<bool>,
    #[serde(default, deserialize_with = "retention_days_change")]
    audit_log_retention_days: Option<i64>,
    api_key_acl_trust_forwarded_ip: Option<bool>,
    forwarded_client_ip_headers: Option<Vec<String>>,
    #[serde(skip)]
    registration: registration::Patch,
    #[serde(skip)]
    captcha: captcha::write::Patch,
    #[serde(skip)]
    auth_sources: serde_json::Map<String, Value>,
    passkey_enabled: Option<bool>,
    balance_low_notify_enabled: Option<bool>,
    balance_low_notify_threshold: Option<f64>,
    balance_low_notify_recharge_url: Option<String>,
    #[serde(default, deserialize_with = "frontend_url_change")]
    frontend_url: Option<String>,
    allow_user_view_error_requests: Option<bool>,
    allow_ungrouped_key_scheduling: Option<bool>,
    totp_enabled: Option<bool>,
    session_binding_enabled: Option<bool>,
    step_up_enabled: Option<bool>,
    site_name: Option<String>,
    site_subtitle: Option<String>,
    backend_mode_enabled: Option<bool>,
    usage_guide_enabled: Option<bool>,
    usage_guide_content_md: Option<String>,
}

fn submitted_balance<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<serde_json::Number>, D::Error> {
    Ok(Some(
        Option::<serde_json::Number>::deserialize(d)?.unwrap_or_else(|| 0.into()),
    ))
}

fn submitted_subscriptions<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Value>, D::Error> {
    Ok(Some(Value::Array(
        Option::<Vec<Value>>::deserialize(d)?.unwrap_or_default(),
    )))
}

fn retention_days_change<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Ok(Some(Option::<i64>::deserialize(d)?.unwrap_or_default()))
}

fn frontend_url_change<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    // The Go request uses a string and tracks presence separately: null clears it.
    Ok(Some(
        Option::<String>::deserialize(d)?
            .unwrap_or_default()
            .trim()
            .to_owned(),
    ))
}

enum Error {
    Directory(crate::user_directory::Error),
    Agreement(&'static str),
    Platform(String),
    SchedulingThreshold(String),
    FastPolicy(String),
    ClientPolicy(String),
    InvalidOauthSchedulingRate,
    InvalidTopK,
    InvalidSchedulerWeight(&'static str),
    InvalidTtftMode,
    RuleInput(&'static str),
    RuleMissing,
    DingtalkInput(&'static str),
    OidcInput(&'static str),
    WechatInput(&'static str),
    BindingReward(&'static str),
    Visibility,
    CaptchaInput(&'static str),
    CaptchaConflict,
    CaptchaProbe,
    AuthSource(&'static str, String, Option<String>),
    TotpKeyRequired,
    PasskeyConfig,
    StepUpEnroll,
    MachineStepUp,
    StepUpMissing,
    StepUpRequired,
    BadInput,
    ClientVersion(&'static str),
    BadFrontendUrl,
    TooLarge,
    Unavailable,
    Revoked,
    FeatureDisabled,
    GuideMissing,
    BackendOnly,
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}
pub(crate) fn step_up_failure(enrolled: bool) -> Response {
    let error = if enrolled {
        Error::StepUpRequired
    } else {
        Error::StepUpMissing
    };
    error.into_response()
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Directory(error) => return error.into_response(),
            Self::SchedulingThreshold(message) => return (StatusCode::BAD_REQUEST, Json(json!({"code":400,"reason":"INVALID_ACCOUNT_SCHEDULING_THRESHOLDS","message":message}))).into_response(),
            Self::Platform(message) | Self::FastPolicy(message) | Self::ClientPolicy(message) => return (StatusCode::BAD_REQUEST, Json(json!({"code":400,"message":message}))).into_response(),
            Self::InvalidOauthSchedulingRate => return (StatusCode::BAD_REQUEST, Json(json!({
                "code":400,"reason":"INVALID_OPENAI_OAUTH_SCHEDULING_RATE_MULTIPLIER",
                "message":"OpenAI OAuth scheduling rate multiplier must be a finite non-negative number"
            }))).into_response(),
            Self::InvalidSchedulerWeight(message) => return (StatusCode::BAD_REQUEST, Json(json!({"code":400,"reason":"INVALID_OPENAI_ADVANCED_SCHEDULER_WEIGHT","message":message}))).into_response(),
            Self::InvalidTopK => return (StatusCode::BAD_REQUEST, Json(json!({
                "code":400,"reason":"INVALID_OPENAI_ADVANCED_SCHEDULER_LB_TOP_K",
                "message":"openai advanced scheduler TopK must be a positive integer or empty"
            }))).into_response(),
            Self::InvalidTtftMode => (StatusCode::INTERNAL_SERVER_ERROR,"internal error"),
            Self::RuleInput(message) | Self::Agreement(message) => (StatusCode::BAD_REQUEST,message),
            Self::RuleMissing => (StatusCode::NOT_FOUND,"Rule not found"),
            Self::DingtalkInput(message) | Self::WechatInput(message) | Self::OidcInput(message) => (StatusCode::BAD_REQUEST,message),
            Self::BindingReward(message) => (StatusCode::BAD_REQUEST,message),
            Self::Visibility => (StatusCode::BAD_REQUEST, "user visibility cannot be enabled while the feature is disabled"),
            Self::CaptchaInput(msg) => (StatusCode::BAD_REQUEST, msg),
            Self::CaptchaConflict => (StatusCode::CONFLICT, "Captcha settings changed during validation"),
            Self::CaptchaProbe => (StatusCode::INTERNAL_SERVER_ERROR, "Captcha credential validation failed"),
            Self::AuthSource(reason, message, group_id) => {
                let mut body = json!({"code":400,"reason":reason,"message":message});
                if let Some(id) = group_id { body["metadata"] = json!({"group_id":id}); }
                return (StatusCode::BAD_REQUEST, Json(body)).into_response();
            }
            Self::TotpKeyRequired => (StatusCode::BAD_REQUEST, "Cannot enable TOTP: TOTP_ENCRYPTION_KEY environment variable must be configured first. Generate a key with 'openssl rand -hex 32' and set it in your environment."),
            Self::PasskeyConfig => (StatusCode::BAD_REQUEST, "Passkey sign-in requires a valid WebAuthn RP ID and allowed HTTPS origins in the deployment configuration"),
            Self::StepUpEnroll => return (StatusCode::BAD_REQUEST, Json(json!({"code":400,"reason":"STEP_UP_ENABLE_REQUIRES_TOTP","message":"Enable two-factor authentication (TOTP) for your account before turning on step-up verification"}))).into_response(),
            Self::MachineStepUp => return crate::auth::Error::MachineStepUp.into_response(),
            Self::StepUpMissing | Self::StepUpRequired => {
                let (code,message)=if matches!(self,Self::StepUpMissing) {("STEP_UP_TOTP_NOT_ENABLED","This operation requires two-factor authentication; please enable TOTP first")} else {("STEP_UP_REQUIRED","This operation requires recent two-factor verification")};
                return (StatusCode::FORBIDDEN,Json(json!({"code":code,"message":message}))).into_response();
            }
            Self::BadInput => (StatusCode::BAD_REQUEST, "Invalid or unsupported settings"),
            Self::ClientVersion(message) => (StatusCode::BAD_REQUEST, message),
            Self::BadFrontendUrl => (StatusCode::BAD_REQUEST, "Frontend URL must be an absolute http(s) URL"),
            Self::TooLarge => (
                StatusCode::BAD_REQUEST,
                "Usage guide content is too large (max 1 MiB)",
            ),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "Settings temporarily unavailable",
            ),
            Self::FeatureDisabled => (StatusCode::NOT_FOUND, "Feature is disabled"),
            Self::BackendOnly => (
                StatusCode::FORBIDDEN,
                "Backend mode is active. User self-service is disabled.",
            ),
            Self::GuideMissing => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({"error":"usage guide not found"})),
                )
                    .into_response();
            }
            Self::Revoked => return crate::auth::Error::AccessRevoked.into_response(),
        };
        (
            status,
            Json(json!({"code":status.as_u16(),"message":message})),
        )
            .into_response()
    }
}
fn ok<T: Serialize>(data: T) -> Json<Value> {
    Json(json!({"code":0,"message":"success","data":data}))
}
async fn public_read(State(store): State<Store>) -> Result<Json<Value>, Error> {
    Ok(ok(store.public_settings().await?))
}
async fn admin_read(_: Admin, State(store): State<Store>) -> Result<Json<Value>, Error> {
    Ok(ok(store.admin_settings().await?))
}
async fn update(
    Admin(who): Admin,
    State(store): State<Store>,
    body: Result<Json<serde_json::Map<String, Value>>, JsonRejection>,
) -> Result<Json<Value>, Error> {
    let mut body = body.map_err(|_| Error::BadInput)?.0;
    if body.keys().any(|k| {
        k.starts_with("openai_advanced_scheduler_")
            || matches!(
                k.as_str(),
                "openai_gateway_policy"
                    | "openai_low_upstream_rate_priority_enabled"
                    | "openai_oauth_scheduling_rate_multiplier"
            )
    }) {
        return Err(Error::BadInput);
    }
    let payment = crate::user_directory::payment_edit::Patch::parse(&mut body, true)
        .map_err(Error::Directory)?;
    let auth_sources = auth_sources::take_changes(&mut body);
    let registration = registration::take_changes(&mut body)?;
    let captcha = captcha::write::take_changes(&mut body)?;
    let email_oauth = email_oauth::take_changes(&mut body)?;
    let platform = platform::take_changes(&mut body)?;
    let fast_policy = fast_policy::take_changes(&mut body)?;
    let weights = scheduler_weights::take_changes(&mut body)?;
    let dingtalk = dingtalk::take_changes(&mut body)?;
    let oidc = oidc::take_changes(&mut body)?;
    let wechat = wechat_connect::take_changes(&mut body)?;
    let mut changes: Changes =
        serde_json::from_value(Value::Object(body)).map_err(|_| Error::BadInput)?;
    changes.payment = payment;
    changes.platform = platform;
    changes.auth_sources = auth_sources;
    changes.registration = registration;
    changes.captcha = captcha;
    changes.email_oauth = email_oauth;
    changes.wechat = wechat;
    changes.dingtalk = dingtalk;
    changes.oidc = oidc;
    changes.scheduler_weights = weights;
    changes.openai_fast_policy_settings = fast_policy;
    if let Some(url) = changes.frontend_url.as_deref()
        && !url.is_empty()
        && !crate::mcp_config::valid_panel_frontend_url(url)
    {
        return Err(Error::BadFrontendUrl);
    }
    if changes
        .usage_guide_content_md
        .as_ref()
        .is_some_and(|s| s.len() > MAX_GUIDE_BYTES)
    {
        return Err(Error::TooLarge);
    }
    if changes.site_name.as_ref().is_some_and(|s| s.len() > 4096)
        || changes
            .site_subtitle
            .as_ref()
            .is_some_and(|s| s.len() > 8192)
    {
        return Err(Error::BadInput);
    }
    Ok(ok(store.update_settings(&who, &changes).await?))
}
async fn guide(who: Subject, State(store): State<Store>) -> Result<Json<Value>, Error> {
    let (content, updated) = store.read_guide(&who.role).await?;
    Ok(ok(json!({"content_md":content,"updated_at":updated})))
}
