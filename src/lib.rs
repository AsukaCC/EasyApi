mod accounts;
mod cron;
pub mod image_request;
pub mod modeltrace;
pub use accounts::expire_proxies;
#[cfg(feature = "legacy-postgres")]
pub use accounts::resolve_legacy_openai_forwarding;
pub use accounts::run_billing_probes;
#[cfg(feature = "legacy-postgres")]
pub use settings::ops::system_logs::project_legacy_logging;
pub use settings::run_quota_alerts;
mod admin_compliance;
mod affiliates;
pub use affiliates::SignupInvitationError;
mod announcements;
mod audit;
mod channel_monitor;
#[cfg(feature = "legacy-postgres")]
pub use channel_monitor::sample::MONITOR_PRIVATE_SAMPLE;
pub use channel_monitor::sample::monitor_sample;
#[cfg(feature = "legacy-postgres")]
pub use settings::risk_control::moderation_excerpt;
mod model_channels;
mod pages;
pub use audit::retention::run as run_audit_retention;
mod auth;
pub use auth::signup_email::SignupEmailError;
pub use auth::signup_verification::{DeliveryCode, VerificationCodeError};
pub mod backup;
mod client_ip;
pub use client_ip::TrustedProxies;
mod decimal;
mod groups;
mod load;
pub mod ops_log_redact;
pub mod payment_config;
mod personal_keys;
mod proxies;
mod reconciliation;
mod responses_sse;
mod settings;
pub use settings::signup_defaults::EmailSignupDefaults;
mod gemini_config;
mod setup;
mod store;
mod subscription_defaults;
mod subscriptions;
pub use subscription_defaults::recover_jobs as recover_default_subscriptions;
pub use subscriptions::expire_and_activate;
pub use subscriptions::run_expiry_reminders;
pub use user_directory::{
    run_payment_expiry, run_payment_expiry_in_zone, run_payment_reconciliation,
};
pub use wallet::run_balance_alerts;

pub async fn maintain_default_subscriptions(
    store: &Store,
    zone: chrono_tz::Tz,
    cursor: &mut String,
) -> Result<(), sqlx::Error> {
    recover_default_subscriptions(store, zone, cursor).await?;
    expire_and_activate(store, zone).await
}
#[cfg(feature = "legacy-postgres")]
pub use subscriptions::{
    checked_receipt as checked_extend_receipt, legacy_extend_namespace, reset_fingerprint,
};
mod mcp_config;
mod mcp_discovery;
mod usage_history;
mod system_tests;
mod user_directory;
pub use mcp_config::FrontendUrl;
pub use mcp_config::McpResource;
#[cfg(feature = "legacy-postgres")]
pub use user_directory::email_blacklist::legacy_blacklist_entries;
pub use user_directory::signup::SignupCreationError;
mod user_error_body;
pub use user_error_body::public_provider_error_type;
/// Source usage NUMERIC(20,10), never a floating point balance or wallet debit.
pub fn usage_cost_e10(raw: &str) -> Option<i128> {
    groups::point_units(raw, 10).ok().filter(|v| *v >= 0)
}
pub mod wallet;
pub mod web;
#[cfg(feature = "legacy-postgres")]
pub use auth::login_rehearsal_router;
#[cfg(feature = "legacy-postgres")]
pub use groups::{legacy_group_admin_config, legacy_group_display};
#[cfg(feature = "legacy-postgres")]
pub use personal_keys::legacy::{LegacyKeyIndex, LegacyPersonalKey};
#[cfg(feature = "legacy-postgres")]
pub fn key_rehearsal_router(store: Store) -> Router {
    group_rehearsal_router(store, chrono_tz::Asia::Shanghai, true)
}
#[cfg(feature = "legacy-postgres")]
pub fn access_rehearsal_router(store: Store) -> Router {
    group_rehearsal_router(store, chrono_tz::Asia::Shanghai, false)
}
#[cfg(feature = "legacy-postgres")]
pub fn group_rehearsal_router(store: Store, zone: chrono_tz::Tz, include_keys: bool) -> Router {
    let mut routes = groups::user_router(store.clone(), zone);
    if include_keys {
        routes = routes.merge(personal_keys::read_router(store.clone()));
    }
    auth::login_rehearsal_router(store.clone()).merge(auth::session_network::routes(routes, store))
}
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequest, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
pub use setup::serve_initial_setup;
use setup::{Setup, SetupError};
pub use store::Store;

pub fn deployment_timezone() -> anyhow::Result<chrono_tz::Tz> {
    Ok(match std::env::var_os("EASYAPI_TIMEZONE") {
        Some(v) => v.to_str().and_then(|s| s.parse().ok()).ok_or_else(|| {
            anyhow::anyhow!("invalid EASYAPI_TIMEZONE; expected an IANA timezone")
        })?,
        None => chrono_tz::Asia::Shanghai,
    })
}

pub fn router(store: Store) -> Router {
    router_with_timezone(store, chrono_tz::Asia::Shanghai)
}
pub fn router_with_timezone(store: Store, timezone: chrono_tz::Tz) -> Router {
    router_with_gateway(store, timezone, None, "0.000001").expect("valid built-in gateway defaults")
}
pub fn router_with_gateway(
    store: Store,
    timezone: chrono_tz::Tz,
    origin: Option<&str>,
    reserve: &str,
) -> anyhow::Result<Router> {
    router_with_paid_gateway(store, timezone, origin, reserve, false)
}
pub use personal_keys::gateway::OpenAiWsConfig;
pub use personal_keys::gateway::recover_message_charges;
pub fn router_with_paid_gateway(
    store: Store,
    timezone: chrono_tz::Tz,
    origin: Option<&str>,
    reserve: &str,
    paid: bool,
) -> anyhow::Result<Router> {
    router_with_transports(
        store,
        timezone,
        origin,
        reserve,
        paid,
        OpenAiWsConfig::default(),
    )
}

pub fn router_with_transports(
    store: Store,
    timezone: chrono_tz::Tz,
    _legacy_origin: Option<&str>,
    reserve: &str,
    paid: bool,
    openai_ws: OpenAiWsConfig,
) -> anyhow::Result<Router> {
    let setup = Setup::new(store.clone());
    let management = setup_routes(setup.clone())
        .merge(settings::router(store.clone()))
        .merge(audit::router(store.clone()))
        .merge(model_channels::router(store.clone()))
        .merge(announcements::router(store.clone(), timezone))
        .merge(affiliates::router(store.clone(), timezone))
        .merge(pages::router(store.clone()))
        .merge(auth::mcp::router(store.clone()))
        .merge(user_directory::router(store.clone(), timezone))
        .merge(groups::router(store.clone(), timezone))
        .merge(usage_history::router(store.clone(), timezone))
        .merge(reconciliation::router(store.clone()))
        .merge(personal_keys::router(store.clone()))
        .merge(personal_keys::gateway::router(
            store.clone(),
            timezone,
            reserve,
            paid,
            openai_ws,
        )?)
        .merge(proxies::router(store.clone()))
        .merge(accounts::router(store.clone()).layer(axum::Extension(timezone)))
        .merge(auth::router(store.clone()).layer(axum::Extension(timezone)))
        .merge(auth::promo::admin::router(store.clone()))
        .route_layer(axum::middleware::from_fn_with_state(
            store.clone(),
            admin_compliance::guard,
        ))
        // Preserve the authenticated receipt endpoints for existing clients.
        .merge(admin_compliance::router(store.clone()))
        .route_layer(axum::middleware::from_fn_with_state(
            store.clone(),
            settings::rate::authenticated,
        ))
        .route_layer(axum::middleware::from_fn_with_state(
            store.clone(),
            auth::bind_global_admin,
        ));
    let management = auth::session_network::routes(management, store.clone());
    let transport = auth::mcp::transport::router(store.clone(), management.clone());
    Ok(management
        .merge(transport)
        .merge(mcp_discovery::router(store.clone()))
        .route(
            "/api/event_logging/batch",
            post(acknowledge_client_events).with_state(setup),
        )
        .layer(axum::middleware::from_fn_with_state(
            store,
            settings::ops::system_logs::access::middleware,
        )))
}

fn setup_routes(setup: Setup) -> Router {
    let routes = Router::new()
        .route("/health", get(|| async { Json(json!({"status":"ok"})) }))
        .route("/setup/status", get(status))
        .route("/setup/install", post(install));
    #[cfg(feature = "setup-diagnostics")]
    let routes = routes.merge(setup::diagnostics::routes());
    routes
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(setup)
}

// The installed upstream acknowledges telemetry without reading or storing its payload.
async fn acknowledge_client_events(State(setup): State<Setup>) -> StatusCode {
    match setup.needs_setup().await {
        Ok(true) => StatusCode::NOT_FOUND,
        Ok(false) => StatusCode::OK,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

async fn status(State(setup): State<Setup>) -> Result<Json<Value>, SetupError> {
    Ok(Json(if setup.needs_setup().await? {
        json!({"code":0,"message":"success","data":{"needs_setup":true,"step":"welcome"}})
    } else {
        json!({"code":0,"data":{"needs_setup":false,"step":"completed"}})
    }))
}

#[derive(Deserialize)]
struct Admin {
    email: String,
    password: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Install {
    admin: Admin,
}

async fn install(State(setup): State<Setup>, req: Request) -> Result<Json<Value>, SetupError> {
    setup.require_uninstalled().await?;
    let admin = Json::<Install>::from_request(req, &setup)
        .await
        .map_err(|_| SetupError::Invalid("Invalid installation request"))?
        .0
        .admin;
    setup.install(admin.email, admin.password).await?;
    Ok(Json(
        json!({"code":0,"message":"success","data":{"message":"Installation completed successfully.","restart":false}}),
    ))
}

impl IntoResponse for SetupError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Installed => (
                StatusCode::FORBIDDEN,
                "Setup is not allowed: system is already installed",
            ),
            Self::Invalid(msg) => (StatusCode::BAD_REQUEST, msg),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error"),
        };
        (
            status,
            Json(json!({"code":status.as_u16(),"message":message})),
        )
            .into_response()
    }
}
mod payment_resume;

#[cfg(feature = "legacy-postgres")]
pub mod legacy_image_task;
