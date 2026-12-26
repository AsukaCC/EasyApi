use crate::{Store, auth::Error, wallet::Amount};
use axum::{Router, routing::get};
mod bind;
pub use bind::SignupInvitationError;
mod code;
mod credit;
mod custom;
mod detail;
pub(crate) mod policy;
pub(crate) mod rebate;
mod records;
mod settlement;
mod transfer;

impl Store {
    pub const AFFILIATE_RATE: &'static str = "affiliate_rebate_rate";
    pub const AFFILIATE_CAP: &'static str = "affiliate_rebate_per_invitee_cap";
    pub const AFFILIATE_REWARD_SETTINGS: [&'static str; 2] = [
        "affiliate_inviter_binding_reward_points",
        "affiliate_invitee_binding_reward_points",
    ];
    // The migration tool still reconciles the historical three-row policy.
    pub const AFFILIATE_POLICY_SETTINGS: [&'static str; 3] = [
        Self::AFFILIATE_RATE,
        "affiliate_rebate_duration_days",
        Self::AFFILIATE_CAP,
    ];
    pub fn affiliate_setting_names() -> impl Iterator<Item = &'static str> {
        Self::AFFILIATE_REWARD_SETTINGS
            .into_iter()
            .chain(Self::AFFILIATE_POLICY_SETTINGS)
            .chain([
                "affiliate_inviter_binding_reward_validity_days",
                "affiliate_invitee_binding_reward_validity_days",
                "affiliate_transfer_validity_days",
            ])
    }
}
pub(crate) const CUSTOM_USERS: &str = "/api/v1/admin/affiliates/users";
pub(crate) const USER_LOOKUP: &str = "/api/v1/admin/affiliates/users/lookup";
pub(crate) const CUSTOM_USER: &str = "/api/v1/admin/affiliates/users/{id}";
pub(crate) const BATCH_RATE: &str = "/api/v1/admin/affiliates/users/batch-rate";
pub(crate) const REBATES: &str = "/api/v1/admin/affiliates/rebates";
pub(crate) const INVITES: &str = "/api/v1/admin/affiliates/invites";
pub(crate) const TRANSFERS: &str = "/api/v1/admin/affiliates/transfers";
pub(crate) const INVITER: &str = "/api/v1/admin/users/{id}/inviter";
pub(crate) const OVERVIEW: &str = "/api/v1/admin/affiliates/users/{id}/overview";
pub(crate) fn router(store: Store, zone: chrono_tz::Tz) -> Router {
    Router::new()
        .route(INVITER, axum::routing::put(custom::update_inviter))
        .route(CUSTOM_USERS, get(custom::list))
        .route(USER_LOOKUP, get(custom::lookup))
        .route(
            CUSTOM_USER,
            axum::routing::put(custom::update).delete(custom::reset),
        )
        .route(BATCH_RATE, axum::routing::post(custom::batch))
        .route(REBATES, get(records::rebates))
        .route(INVITES, get(records::invites))
        .route(TRANSFERS, get(records::transfers))
        .route(OVERVIEW, get(records::overview))
        .route("/api/v1/user/aff", get(detail::get))
        .route(
            "/api/v1/user/aff/transfer",
            axum::routing::post(transfer::post),
        )
        .route("/api/v1/user/aff/bind", axum::routing::post(bind::submit))
        .route(
            "/api/v1/user/aff/code/regenerate",
            axum::routing::post(code::regenerate),
        )
        .layer(axum::Extension(zone))
        .with_state(store)
}

fn timestamp(us: i64) -> Result<String, Error> {
    let dt = chrono::DateTime::from_timestamp_micros(us).ok_or(Error::Unavailable)?;
    let base = dt.format("%Y-%m-%dT%H:%M:%S").to_string();
    let fraction = format!("{:06}", dt.timestamp_subsec_micros());
    let fraction = fraction.trim_end_matches('0');
    Ok(if fraction.is_empty() {
        format!("{base}Z")
    } else {
        format!("{base}.{fraction}Z")
    })
}

pub(crate) async fn reward_config(
    db: &mut sqlx::SqliteConnection,
) -> Result<[Amount; 2], sqlx::Error> {
    let [inviter, invitee] = Store::AFFILIATE_REWARD_SETTINGS;
    let (first, second): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT (SELECT value FROM affiliate_reward_settings WHERE name=?),
                (SELECT value FROM affiliate_reward_settings WHERE name=?)",
    )
    .bind(inviter)
    .bind(invitee)
    .fetch_one(db)
    .await?;
    Ok([first, second].map(|raw| {
        raw.and_then(|value| value.trim().parse().ok())
            .and_then(|value| policy::fixed(&value, false))
            .unwrap_or_default()
            .min(policy::max_reward())
    }))
}
