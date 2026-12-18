//! Operator directory and transactional restoration of retained users.
mod attributes;
mod balance_history;
mod balance_write;
pub(crate) use balance_write::payment_edit;
mod bulk_limits;
mod create;
mod detail;
mod edit;
pub(crate) mod signup;
pub(crate) use edit::{replace_email_identity, valid_email};
pub(crate) use restore::require_email_source;
pub(crate) mod email_blacklist;
mod grants;
mod levels;
pub(crate) use levels::{read_tiers, select_default_rule};
mod mcp_grants;
mod payment_orders;
pub(crate) use payment_orders::RebateOrder;
mod tickets;
pub use payment_orders::{
    run_payment_expiry, run_payment_expiry_in_zone, run_payment_reconciliation,
};
mod platform_quotas;
mod provider_directory;
pub(crate) use payment_orders::member::payment_owner_role;
pub(crate) use platform_quotas::write::PLATFORMS as QUOTA_PLATFORMS;
mod payment_plans;
mod point_changes;
mod purge;
mod redeem;
mod repo;
mod restore;
mod rows;
mod scoped;
use crate::auth::scoped::{AdminCredential, ScopedPermission};
mod rpm_status;
mod usage;
use crate::{
    Store, auth,
    usage_history::{ListParams, list_pagination},
};
pub(crate) use attributes::ilike_pattern;
use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
pub(crate) use repo::history_source;
pub(crate) use repo::{time_cmp, wallet_cmp};
pub(crate) use restore::bindable;
pub(crate) use restore::email_cmp;
pub(crate) use restore::normalized;
pub(crate) use rows::{NoticePreferences, subscription_users};
use serde_json::json;
pub(crate) use usage::snapshot;
pub(crate) use usage::{Sort as UsageSort, sort_ids as sort_by_usage};

pub(crate) enum Error {
    McpGrantNotFound,
    Compliance,
    InvalidBlacklist(Vec<String>),
    BlacklistTooLarge,
    Auth(auth::Error),
    Data,
    BadId,
    NotFound,
    NotArchived,
    EmailExists,
    UnknownOwners,
    BadUpdate,
    QuotaInput(String),
    QuotaNotFound,
    CreatePolicyUnavailable,
    AttributeNotFound,
    AttributeKeyExists,
    AttributePattern(String),
    AttributeInvalid(String),
    BatchWrite,
    BatchUsageRead,
    DeprecatedRates,
    InvalidLevelAssignment,
    InvalidLevelRule,
    LevelRuleNotFound,
    LevelRuleDisabled,
    LevelRuleReferenced,
    LevelRuleHasMembers,
    LevelDefaultProtected,
    LevelData,
    BalanceHistoryData,
    PointHistoryData,
    WalletPolicyUnavailable,
    OrderUnavailable,
    OrderCreate(StatusCode, &'static str, &'static str),
    RechargeRange(String, String),
    PaymentRateLimited(&'static str, &'static str, serde_json::Value),
    PaymentChannel(StatusCode, &'static str, &'static str, serde_json::Value),
    OrderArchiveUnavailable,
    CancelDependency(&'static str, &'static str),
    OrderArchiveConflict(&'static str, &'static str),
    OrderNotFound,
    RedeemFailure(StatusCode, &'static str, String),
    RedeemMissing,
    RedeemUsed,
    RedeemStorage,
    PlanNotFound,
    PlanStorage,
    PendingPlanOrders(i64),
    PendingProviderOrders(i64),
    OtherOrder,
    PaymentFeatureDisabled,
    PaymentConfigUnproven,
    RefundProvidersUnproven,
    WalletKeyConflict,
    WalletReceipt(crate::proxies::Error),
    WalletReceiptUnavailable,
    InvalidGroupReference,
    IdentityConflict,
    IdentityChannelSave,
    Protected(&'static str, &'static str),
    StepUp(crate::proxies::Error),
}
type Result<T> = std::result::Result<T, Error>;
impl From<auth::Error> for Error {
    fn from(e: auth::Error) -> Self {
        Self::Auth(e)
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Data
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, reason, msg) = match self {
            Self::OrderCreate(status,reason,message)=>(status,reason,message),
            Self::PaymentChannel(status,reason,message,metadata)=>return (status,[(header::CACHE_CONTROL,"no-store")],Json(json!({"code":status.as_u16(),"reason":reason,"message":message,"metadata":metadata}))).into_response(),
            Self::PaymentRateLimited(reason,message,metadata)=>return (StatusCode::TOO_MANY_REQUESTS,[(header::CACHE_CONTROL,"no-store")],Json(json!({"code":429,"reason":reason,"message":message,"metadata":metadata}))).into_response(),
            Self::RechargeRange(min,max)=> return (StatusCode::BAD_REQUEST,[(header::CACHE_CONTROL,"no-store")],Json(json!({"code":400,"reason":"INVALID_AMOUNT","message":"amount out of range","metadata":{"min":min,"max":max}}))).into_response(),
            Self::PlanNotFound => (StatusCode::NOT_FOUND,"PLAN_NOT_FOUND","subscription plan not found"),
            Self::PendingProviderOrders(n) => return (StatusCode::CONFLICT,[(header::CACHE_CONTROL,"no-store")],Json(json!({"code":409,"reason":"PENDING_ORDERS","message":format!("this instance has {n} in-progress orders and cannot be deleted — wait for orders to complete or disable the instance first")}))).into_response(),
            Self::PlanStorage => (StatusCode::INTERNAL_SERVER_ERROR,"","internal error"),
            Self::PendingPlanOrders(n) => return (StatusCode::CONFLICT,[(header::CACHE_CONTROL,"no-store")],Json(json!({"code":409,"reason":"PENDING_ORDERS","message":format!("this plan has {n} in-progress orders and cannot be deleted — wait for orders to complete first")}))).into_response(),
            Self::McpGrantNotFound => (StatusCode::NOT_FOUND,"MCP_GRANT_NOT_FOUND","MCP authorization not found"),
            Self::Compliance => (StatusCode::LOCKED,"ADMIN_COMPLIANCE_ACK_REQUIRED","administrator compliance acknowledgement is required"),
            Self::InvalidBlacklist(entries) => {
                let sample=&entries[..entries.len().min(10)];
                return (StatusCode::BAD_REQUEST,[(header::CACHE_CONTROL,"no-store")],Json(json!({"code":400,"reason":"EMAIL_BLACKLIST_INVALID_ENTRY","message":format!("invalid email address ({}): {}",entries.len(),sample.join(", ")),"metadata":{"invalid_count":entries.len().to_string(),"invalid_entries":sample.join(",")}}))).into_response()
            },
            Self::BlacklistTooLarge => return (StatusCode::BAD_REQUEST,[(header::CACHE_CONTROL,"no-store")],Json(json!({"code":400,"reason":"EMAIL_BLACKLIST_TOO_LARGE","message":"email blacklist cannot exceed 20000 entries","metadata":{"max":"20000"}}))).into_response(),
            Self::Auth(e) => return e.into_response(),
            Self::StepUp(e) => return e.into_response(),
            Self::Protected(reason, message) => (StatusCode::BAD_REQUEST, reason, message),
            Self::QuotaInput(ref msg) => (StatusCode::BAD_REQUEST, "", msg.as_str()),
            Self::QuotaNotFound => (StatusCode::NOT_FOUND, "", "user platform quota not found"),
            Self::Data => (
                StatusCode::SERVICE_UNAVAILABLE,
                "USER_DIRECTORY_INCOMPLETE",
                "User directory data is incomplete",
            ),
            Self::BadId => (StatusCode::BAD_REQUEST, "", "Invalid user ID"),
            Self::AttributeKeyExists => (
                StatusCode::CONFLICT,
                "ATTRIBUTE_KEY_EXISTS",
                "attribute key already exists",
            ),
            Self::AttributePattern(ref msg) => (
                StatusCode::BAD_REQUEST,
                "INVALID_ATTRIBUTE_PATTERN",
                msg.as_str(),
            ),
            Self::AttributeNotFound => (
                StatusCode::NOT_FOUND,
                "ATTRIBUTE_DEFINITION_NOT_FOUND",
                "attribute definition not found",
            ),
            Self::AttributeInvalid(ref msg) => (
                StatusCode::BAD_REQUEST,
                "ATTRIBUTE_VALIDATION_FAILED",
                msg.as_str(),
            ),
            Self::BatchWrite => (StatusCode::INTERNAL_SERVER_ERROR, "", "internal error"),
            Self::BatchUsageRead => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "",
                "Failed to get user usage stats",
            ),
            Self::BadUpdate => (
                StatusCode::BAD_REQUEST,
                "",
                "Invalid or unsupported user update",
            ),
            Self::CreatePolicyUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "USER_CREATION_POLICY_UNAVAILABLE",
                "Default user settings have not been reconciled",
            ),
            Self::DeprecatedRates => (
                StatusCode::BAD_REQUEST,
                "USER_GROUP_RATE_DEPRECATED",
                "user group rate overrides are retired; assign a user level rule instead",
            ),
            Self::InvalidLevelAssignment => (
                StatusCode::BAD_REQUEST,
                "USER_LEVEL_RULE_ASSIGNMENT_INVALID",
                "invalid user level rule assignment",
            ),
            Self::InvalidLevelRule => (
                StatusCode::BAD_REQUEST,
                "USER_LEVEL_RULE_INVALID",
                "invalid user level rule",
            ),
            Self::LevelRuleNotFound => (
                StatusCode::NOT_FOUND,
                "USER_LEVEL_RULE_NOT_FOUND",
                "user level rule not found",
            ),
            Self::LevelRuleDisabled => (
                StatusCode::CONFLICT,
                "USER_LEVEL_RULE_DISABLED",
                "the user level rule is disabled",
            ),
            Self::LevelRuleReferenced => (
                StatusCode::CONFLICT,
                "USER_LEVEL_RULE_REFERENCED",
                "user level rule is still referenced",
            ),
            Self::LevelRuleHasMembers => (
                StatusCode::CONFLICT,
                "USER_LEVEL_RULE_HAS_MEMBERS",
                "move assigned users before disabling or deleting this rule",
            ),
            Self::LevelDefaultProtected => (
                StatusCode::CONFLICT,
                "USER_LEVEL_DEFAULT_PROTECTED",
                "the default user level rule cannot be disabled or deleted",
            ),
            Self::BalanceHistoryData => (
                StatusCode::SERVICE_UNAVAILABLE,
                "WALLET_HISTORY_UNAVAILABLE",
                "Wallet history has not been reconciled",
            ),
            Self::PointHistoryData => (
                StatusCode::SERVICE_UNAVAILABLE,
                "POINT_CHANGES_UNAVAILABLE",
                "Point change query is unavailable",
            ),
            Self::WalletPolicyUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "WALLET_POLICY_UNAVAILABLE",
                "Wallet adjustment policy has not been reconciled",
            ),
            Self::OrderUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "PAYMENT_ORDER_HISTORY_UNAVAILABLE",
                "Payment order history is unavailable",
            ),
            Self::RedeemFailure(status, reason, message) => return (status,Json(json!({"code": status.as_u16(), "reason": reason, "message": message}))).into_response(),
            Self::RedeemUsed => (StatusCode::CONFLICT, "REDEEM_CODE_USED", "redeem code already used"),
            Self::RedeemStorage => (StatusCode::INTERNAL_SERVER_ERROR, "", "Internal server error"),
            Self::RedeemMissing => (StatusCode::NOT_FOUND,"REDEEM_CODE_NOT_FOUND","redeem code not found"),
            Self::OrderNotFound => (StatusCode::NOT_FOUND, "NOT_FOUND", "order not found"),
            Self::OtherOrder => (
                StatusCode::FORBIDDEN,
                "FORBIDDEN",
                "no permission for this order",
            ),
            Self::CancelDependency(reason, msg) => (StatusCode::SERVICE_UNAVAILABLE, reason, msg),
            Self::PaymentFeatureDisabled => (StatusCode::NOT_FOUND, "", "Feature is disabled"),
            Self::PaymentConfigUnproven => (
                StatusCode::SERVICE_UNAVAILABLE,
                "PAYMENT_CONFIG_UNAVAILABLE",
                "Payment configuration is unavailable",
            ),
            Self::RefundProvidersUnproven => (
                StatusCode::SERVICE_UNAVAILABLE,
                "REFUND_PROVIDERS_UNAVAILABLE",
                "Refund provider directory is unavailable",
            ),
            Self::OrderArchiveUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "PAYMENT_ORDER_ARCHIVE_UNAVAILABLE",
                "Order cancellation evidence is unavailable",
            ),
            Self::OrderArchiveConflict(reason, message) => (StatusCode::CONFLICT, reason, message),
            Self::WalletReceipt(e) => return e.into_response(),
            Self::WalletReceiptUnavailable => (StatusCode::SERVICE_UNAVAILABLE,"IDEMPOTENCY_STORE_UNAVAILABLE","idempotency store unavailable"),
            Self::WalletKeyConflict => (
                StatusCode::CONFLICT,
                "IDEMPOTENCY_KEY_CONFLICT",
                "idempotency key reused with different payload",
            ),
            Self::LevelData => (
                StatusCode::SERVICE_UNAVAILABLE,
                "USER_LEVEL_RULES_UNAVAILABLE",
                "user level rule data is incomplete",
            ),
            Self::InvalidGroupReference => {
                (StatusCode::INTERNAL_SERVER_ERROR, "", "internal error")
            }
            Self::IdentityChannelSave => (StatusCode::INTERNAL_SERVER_ERROR, "ADMIN_AUTH_IDENTITY_CHANNEL_SAVE_FAILED", "failed to save auth identity channel"),
            Self::IdentityConflict => (
                StatusCode::CONFLICT,
                "AUTH_IDENTITY_OWNERSHIP_CONFLICT",
                "auth identity already belongs to another user",
            ),
            Self::NotFound => (StatusCode::NOT_FOUND, "USER_NOT_FOUND", "user not found"),
            Self::NotArchived => (
                StatusCode::CONFLICT,
                "USER_NOT_ARCHIVED",
                "user is not archived",
            ),
            Self::EmailExists => (StatusCode::CONFLICT, "EMAIL_EXISTS", "email already exists"),
            Self::UnknownOwners => (
                StatusCode::SERVICE_UNAVAILABLE,
                "EMAIL_IDENTITY_SOURCE_INCOMPLETE",
                "Email identity ownership has not been reconciled",
            ),
        };
        let mut body = json!({"code":status.as_u16(),"message":msg});
        if !reason.is_empty() {
            body["reason"] = json!(reason);
        }
        (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
    }
}
pub(crate) fn router(store: Store, timezone: chrono_tz::Tz) -> Router {
    let snapshots = usage::Snapshots::default();
    let payment_cycle = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    Router::new()
        .merge(email_blacklist::router())
        .merge(redeem::router(timezone))
        .route(
            "/api/v1/auth/oauth/wechat/payment/start",
            get(payment_orders::wechat_oauth::start),
        )
        .route(
            "/api/v1/auth/oauth/wechat/payment/callback",
            get(payment_orders::wechat_oauth::callback),
        )
        .route(
            "/api/v1/payment/webhook/wxpay",
            post(move |s, r| payment_orders::receive_wxpay(s, r, timezone)),
        )
        .route(
            "/api/v1/payment/webhook/alipay",
            post(move |s, r| payment_orders::receive_alipay(s, r, timezone)),
        )
        .route(
            "/api/v1/payment/webhook/easypay",
            get(move |s, r| payment_orders::receive_easypay(s, r, timezone))
                .post(move |s, r| payment_orders::receive_easypay(s, r, timezone)),
        )
        .route(
            "/api/v1/payment/webhook/airwallex",
            post(move |s, r| payment_orders::receive_airwallex(s, r, timezone)),
        )
        .route(
            "/api/v1/payment/webhook/stripe",
            post(move |s, r| payment_orders::webhook::receive(s, r, timezone)),
        )
        .route(
            "/api/v1/payment/orders/verify",
            post(move |s, h, b| payment_orders::public_verify::member(s, h, timezone, b)),
        )
        .route(
            "/api/v1/payment/public/orders/verify",
            post(payment_orders::public_verify::verify).layer(
                axum::middleware::from_fn_with_state(
                    store.clone(),
                    crate::settings::rate::payment_verify,
                ),
            ),
        )
        .route(
            "/api/v1/payment/public/orders/resolve",
            post(move |s, b| payment_orders::resume::resolve(s, timezone, b)),
        )
        .route(
            "/api/v1/payment/orders",
            post(move |s, h, b| {
                payment_orders::create::submit(s, h, b, timezone, payment_cycle.clone())
            }),
        )
        .route(
            "/api/v1/payment/orders/my",
            get(payment_orders::member::list),
        )
        .route(
            "/api/v1/payment/orders/refund-eligible-providers",
            get(payment_orders::member::providers),
        )
        .route(
            "/api/v1/payment/orders/{id}",
            get(payment_orders::member::detail).delete(payment_orders::member::archive),
        )
        .route(
            "/api/v1/admin/payment/dashboard",
            get(move |s, a, q| payment_orders::dashboard::get(s, a, q, timezone)),
        )
        .route("/api/v1/admin/payment/orders", get(payment_orders::list))
        .route(
            "/api/v1/admin/payment/orders/{id}/refund/query",
            post(payment_orders::query_refund),
        )
        .route(
            "/api/v1/payment/orders/{id}/refund-quote",
            get(payment_orders::refund_quote::get),
        )
        .route(
            "/api/v1/admin/payment/orders/{id}/retry",
            post(move |s, p, a| payment_orders::admin_retry(s, p, a, timezone)),
        )
        .route("/api/v1/payment/config", get(payment_plans::member::config))
        .route(
            "/api/v1/payment/checkout-info",
            get(payment_plans::member::checkout),
        )
        .route("/api/v1/payment/limits", get(payment_plans::member::limits))
        .route("/api/v1/payment/plans", get(payment_plans::member::list))
        .route(
            "/api/v1/admin/payment/plans",
            get(payment_plans::list).post(payment_plans::write::create),
        )
        .route(
            "/api/v1/admin/payment/plans/{id}",
            put(payment_plans::write::update).delete(payment_plans::write::delete),
        )
        .route(
            "/api/v1/payment/orders/{id}/cancel",
            post(move |s, p, h| payment_orders::cancel::member(s, p, h, timezone)),
        )
        .route(
            "/api/v1/admin/payment/orders/{id}/cancel",
            post(move |s, p, credential| payment_orders::cancel::admin(s, p, credential, timezone)),
        )
        .route(
            "/api/v1/admin/payment/orders/{id}",
            get(payment_orders::detail).delete(payment_orders::archive),
        )
        .route(
            "/api/v1/admin/users/{id}/balance",
            post(balance_write::update),
        )
        .route(
            "/api/v1/admin/payment/providers",
            get(provider_directory::list).post(provider_directory::managed::create),
        )
        .route(
            "/api/v1/admin/payment/providers/{id}",
            axum::routing::delete(provider_directory::remove)
                .put(provider_directory::managed::edit::update),
        )
        .route(
            "/api/v1/admin/payment/config",
            get(balance_write::payment_config).put(payment_edit::update),
        )
        .route(
            "/api/v1/admin/users/batch-limits",
            post(bulk_limits::limits),
        )
        .route(
            "/api/v1/admin/users/batch-concurrency",
            post(bulk_limits::concurrency),
        )
        .route(
            "/api/v1/admin/users/point-changes",
            get(point_changes::list),
        )
        .route(
            "/api/v1/admin/users/{id}",
            get(user_detail).put(update_user).delete(delete_user),
        )
        .route(
            "/api/v1/admin/users/level-rules",
            get(levels::list_rules).post(levels::create_rule),
        )
        .route(
            "/api/v1/admin/users/{id}/level-rules",
            get(levels::user_rules).put(levels::replace_user_rules),
        )
        .route(
            "/api/v1/admin/users/level-rules/{id}",
            get(levels::get_rule)
                .put(levels::update_rule)
                .delete(levels::delete_rule),
        )
        .route(
            "/api/v1/admin/users/level-rules/{id}/default",
            put(levels::set_default_rule),
        )
        .route(
            "/api/v1/admin/users/level-rules/{id}/members",
            get(levels::list_rule_members),
        )
        .route(
            "/api/v1/admin/users/level-rules/assignments/batch",
            post(levels::batch_assign_rules),
        )
        .route(
            "/api/v1/admin/users/{id}/auth-identities",
            post(bind_identity),
        )
        .route("/api/v1/admin/users/{id}/restore", post(restore_user))
        .route("/api/v1/admin/users/{id}/rpm-status", get(user_rpm_status))
        .route(
            "/api/v1/admin/users/{id}/platform-quotas",
            get(move |s, p, h| platform_quotas::admin(s, p, h, timezone))
                .put(move |s, p, h, b| platform_quotas::write::replace(s, p, h, b, timezone)),
        )
        .route(
            "/api/v1/admin/users/{id}/platform-quotas/reset",
            post(move |s, p, h, b| platform_quotas::write::reset(s, p, h, b, timezone)),
        )
        .route(
            "/api/v1/user/platform-quotas",
            get(move |s, h| platform_quotas::member(s, h, timezone)),
        )
        .route(
            "/api/v1/admin/users/level-profiles/batch",
            post(move |s, h, b| levels::batch_profiles(s, h, b, timezone)),
        )
        .route(
            "/api/v1/admin/users/{id}/balance-history",
            get(user_balance_history),
        )
        .route(
            "/api/v1/admin/users",
            get(move |s, q, h| list(s, q, h, false, timezone))
                .post(move |s, h, b| create::handle(s, h, b, timezone)),
        )
        .route(
            "/api/v1/admin/user-attributes",
            get(attributes::definitions).post(attributes::manage::create),
        )
        .route(
            "/api/v1/admin/user-attributes/reorder",
            put(attributes::manage::reorder),
        )
        .route(
            "/api/v1/admin/user-attributes/{id}",
            put(attributes::manage::update).delete(attributes::manage::delete),
        )
        .route(
            "/api/v1/admin/user-attributes/batch",
            post(attributes::batch),
        )
        .route(
            "/api/v1/admin/users/{id}/attributes",
            get(attributes::values::get).put(attributes::values::put),
        )
        .route(
            "/api/v1/admin/dashboard/users-usage",
            post(move |s, h, b| usage::batch(s, h, b, timezone, snapshots.clone())),
        )
        .route(
            "/api/v1/admin/users/archived",
            get(move |s, q, h| list(s, q, h, true, timezone)),
        )
        .with_state(store)
}
fn user_id(id: &str) -> Result<String> {
    Ok(uuid::Uuid::parse_str(id.trim())
        .map_err(|_| Error::BadId)?
        .to_string())
}
async fn delete_user(
    State(store): State<Store>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    let claims = store.admin_claims(&headers)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = Store::admin_on(&mut tx, &claims).await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &actor.id).await? {
        return Err(Error::Compliance);
    }
    crate::proxies::require_admin_step_up(&mut tx, &actor)
        .await
        .map_err(Error::StepUp)?;
    purge::apply(&mut tx, &user_id(&id)?).await?;
    tx.commit().await?;
    Ok(success(
        json!({"message":"User permanently deleted successfully","mode":"permanently_deleted"}),
    ))
}
async fn user_rpm_status(
    State(store): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let actor = credential
        .actor_on(&mut tx, ScopedPermission::UsersRead)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &actor).await? {
        return Err(Error::Compliance);
    }
    let data = rpm_status::read(&mut tx, &user_id(&id)?).await?;
    tx.commit().await?;
    Ok(success(data))
}
async fn user_detail(
    State(store): State<Store>,
    Path(id): Path<String>,
    RawQuery(raw): RawQuery,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let fields = scoped::UserFields::authorized(&mut tx, &credential, false).await?;
    let include_deleted =
        ListParams::parse(raw.as_deref().unwrap_or("")).raw("include_deleted") == "true";
    let data = detail::read(&mut tx, &user_id(&id)?, include_deleted).await?;
    tx.commit().await?;
    Ok(success(match fields {
        Some(fields) => fields.project(&data, !include_deleted),
        None => data,
    }))
}
async fn user_balance_history(
    State(store): State<Store>,
    Path(id): Path<String>,
    RawQuery(raw): RawQuery,
    credential: crate::auth::scoped::AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, crate::auth::scoped::ScopedPermission::BalanceRead)
        .await?;
    let (page, size) = list_pagination(&ListParams::parse(raw.as_deref().unwrap_or("")), 1000);
    let data = balance_history::read(&mut tx, &user_id(&id)?, page, size).await?;
    tx.commit().await?;
    Ok(success(data))
}
fn success(data: serde_json::Value) -> Response {
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(success_payload(data)),
    )
        .into_response()
}
fn success_payload(data: serde_json::Value) -> serde_json::Value {
    json!({"code":0,"message":"success","data":data})
}
async fn bind_identity(
    State(store): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
    body: std::result::Result<axum::body::Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &actor).await? {
        return Err(Error::Compliance);
    }
    let id = user_id(&id)?;
    let invalid = || Error::Protected("", "Invalid request: invalid identity document");
    let body = body.map_err(|_| invalid())?;
    let input = serde_json::from_slice(&body).map_err(|_| invalid())?;
    let result = auth::admin_binding::bind(&store, &mut tx, &id, input).await?;
    tx.commit().await?;
    Ok(success(result))
}
async fn update_user(
    State(store): State<Store>,
    Path(id): Path<String>,
    h: HeaderMap,
    body: std::result::Result<Json<edit::Update>, axum::extract::rejection::JsonRejection>,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    Store::admin_on(&mut *store.0.acquire().await?, &claims).await?;
    let id = user_id(&id)?;
    let mut update = body.map_err(|_| Error::BadUpdate)?.0;
    let hash = update.prepare(&store).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = Store::admin_on(&mut tx, &claims).await?;
    let data = update.apply(&mut tx, &actor, &id, hash).await?;
    tx.commit().await?;
    Ok(success(data))
}
async fn restore_user(
    State(store): State<Store>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = Store::admin_on(&mut tx, &claims).await?;
    let id = user_id(&id)?;
    let data = restore::apply(&mut tx, &actor.id, &id).await?;
    tx.commit().await?;
    Ok(success(data))
}
async fn list(
    State(store): State<Store>,
    RawQuery(raw): RawQuery,
    credential: AdminCredential,
    archived: bool,
    timezone: chrono_tz::Tz,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let fields = scoped::UserFields::authorized(&mut tx, &credential, archived).await?;
    let raw = raw.as_deref().unwrap_or("");
    let params = ListParams::parse(raw);
    let (page, size) = list_pagination(&params, 1000);
    let mut filters = repo::Query::parse(&params, raw, archived)?;
    if fields.is_some() {
        filters.subscriptions = false;
    }
    let mut data = repo::read(&mut tx, &store, &filters, page, size, timezone).await?;
    tx.commit().await?;
    if let Some(fields) = fields {
        for user in data["items"].as_array_mut().ok_or(Error::Data)? {
            *user = fields.project(user, false);
        }
    }
    Ok(success(data))
}
