use crate::{
    Store,
    auth::{Error, scoped::AdminReader},
    decimal::Decimal,
    wallet::Amount,
};
use axum::{
    Json, Router,
    extract::State,
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
mod bind;
pub use bind::SignupInvitationError;
mod code;
mod custom;
mod detail;
pub(crate) mod policy;
mod progress;
pub(crate) mod rebate;
mod records;
mod start;
mod transfer;
mod worker;

impl Store {
    pub const AFFILIATE_TRANSFER_VALIDITY: &'static str = "affiliate_transfer_validity_days";
    pub fn affiliate_setting_names() -> impl Iterator<Item = &'static str> {
        Self::AFFILIATE_REWARD_SETTINGS
            .into_iter()
            .chain(Self::AFFILIATE_POLICY_SETTINGS)
            .chain([Self::AFFILIATE_TRANSFER_VALIDITY])
    }
    pub const AFFILIATE_RATE: &'static str = "affiliate_rebate_rate";
    pub const AFFILIATE_POLICY_SETTINGS: [&'static str; 3] = [
        Self::AFFILIATE_RATE,
        "affiliate_rebate_duration_days",
        "affiliate_rebate_per_invitee_cap",
    ];
    pub const AFFILIATE_REWARD_SETTINGS: [&'static str; 4] = [
        "affiliate_inviter_binding_reward_points",
        "affiliate_inviter_binding_reward_validity_days",
        "affiliate_invitee_binding_reward_points",
        "affiliate_invitee_binding_reward_validity_days",
    ];
}
pub(crate) const CUSTOM_USERS: &str = "/api/v1/admin/affiliates/users";
pub(crate) const USER_LOOKUP: &str = "/api/v1/admin/affiliates/users/lookup";
pub(crate) const CUSTOM_USER: &str = "/api/v1/admin/affiliates/users/{id}";
pub(crate) const BATCH_RATE: &str = "/api/v1/admin/affiliates/users/batch-rate";
pub(crate) const REBATES: &str = "/api/v1/admin/affiliates/rebates";
pub(crate) const INVITES: &str = "/api/v1/admin/affiliates/invites";
pub(crate) const TRANSFERS: &str = "/api/v1/admin/affiliates/transfers";
pub(crate) const OVERVIEW: &str = "/api/v1/admin/affiliates/users/{id}/overview";
pub(crate) const PREVIEW: &str = "/api/v1/admin/affiliates/reward-backfill/preview";
pub(crate) const BACKFILL: &str = "/api/v1/admin/affiliates/reward-backfill";
pub(crate) const PROGRESS: &str = "/api/v1/admin/affiliates/reward-backfill/{id}";
#[derive(Clone)]
pub(crate) struct CreatedRun(pub String);
#[derive(Clone)]
pub(crate) struct EligibleRelations(pub i64);
pub(crate) fn router(store: Store, zone: chrono_tz::Tz) -> Router {
    Router::new()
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
        .route(PREVIEW, get(preview))
        .route(BACKFILL, axum::routing::post(start::submit))
        .route(PROGRESS, get(progress::detail))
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
        .layer(axum::Extension(worker::Workers::default()))
        .with_state(store)
}

fn reward(values: &HashMap<String, String>, points: &str, days: &str) -> (i128, i64) {
    // Match Go's ParseFloat on stored settings, then quantize once before fixed-point arithmetic.
    let parsed = values
        .get(points)
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or_default()
        .clamp(0.0, 1_000_000_000.0);
    let units = parsed
        .to_string()
        .parse()
        .ok()
        .and_then(|n| Decimal::magnitude(&n))
        .and_then(|d| d.units(8))
        .unwrap_or_default();
    let days = values
        .get(days)
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(90)
        .min(3650);
    (units, days)
}

pub(crate) async fn reward_config(
    db: &mut sqlx::SqliteConnection,
) -> Result<[(i128, i64); 2], sqlx::Error> {
    let settings: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM affiliate_reward_settings")
            .fetch_all(&mut *db)
            .await?;
    let values = settings.into_iter().collect();
    let [inviter_points, inviter_days, invitee_points, invitee_days] =
        Store::AFFILIATE_REWARD_SETTINGS;
    Ok([
        reward(&values, inviter_points, inviter_days),
        reward(&values, invitee_points, invitee_days),
    ])
}

struct Snapshot {
    inviter: Amount,
    inviter_days: i64,
    invitee: Amount,
    invitee_days: i64,
    count: i64,
    token: String,
}
impl Snapshot {
    fn config(&self) -> Value {
        json!({"inviter_points":self.inviter.number(), "inviter_validity_days":self.inviter_days,
               "invitee_points":self.invitee.number(), "invitee_validity_days":self.invitee_days})
    }
}
async fn snapshot(db: &mut sqlx::SqliteConnection) -> Result<Snapshot, Error> {
    let [(inviter, inviter_days), (invitee, invitee_days)] = reward_config(db).await?;
    let mut count = 0i64;
    let mut hash = md5::Md5::new();
    let mut rows=sqlx::query_as::<_,(String,String)>("SELECT a.user_id,a.inviter_id FROM user_affiliates a JOIN users e ON e.id=a.user_id AND e.deleted_at IS NULL JOIN users i ON i.id=a.inviter_id AND i.deleted_at IS NULL WHERE a.binding_reward_version=0 ORDER BY a.user_id").fetch(&mut *db);
    while let Some((user, inviter)) = rows.try_next().await? {
        if count > 0 {
            hash.update(b",");
        }
        hash.update(user.as_bytes());
        hash.update(b":");
        hash.update(inviter.as_bytes());
        count += 1;
    }
    drop(rows);
    let scope = if count == 0 {
        String::new()
    } else {
        hex::encode(hash.finalize())
    };
    let inviter = Amount::from_units(inviter).ok_or(Error::Unavailable)?;
    let invitee = Amount::from_units(invitee).ok_or(Error::Unavailable)?;
    let token = hex::encode(Sha256::digest(format!(
        "{}:{inviter_days}:{}:{invitee_days}:{count}:{scope}",
        inviter.text(),
        invitee.text()
    )));
    Ok(Snapshot {
        inviter,
        inviter_days,
        invitee,
        invitee_days,
        count,
        token,
    })
}
async fn preview(State(store): State<Store>, _: AdminReader) -> Result<Response, Error> {
    let mut db = store.0.begin().await?;
    let snapshot = snapshot(&mut db).await?;
    db.commit().await?;
    let Snapshot {
        count,
        inviter,
        invitee,
        ..
    } = snapshot;
    let data: Value = json!({
        "config":snapshot.config(),
        "eligible_relations":count,
        "estimated_inviter_grants":if inviter>Amount::default() {count} else {0},
        "estimated_invitee_grants":if invitee>Amount::default() {count} else {0},
        "estimated_inviter_points":inviter.times_count(count).ok_or(Error::Unavailable)?.number(),
        "estimated_invitee_points":invitee.times_count(count).ok_or(Error::Unavailable)?.number(),
        "preview_token":snapshot.token
    });
    let mut response = Json(json!({"code":0,"message":"success","data":data})).into_response();
    response.extensions_mut().insert(EligibleRelations(count));
    Ok(response)
}
