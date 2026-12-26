use super::{code, credit, detail, reward_config};
use crate::{Store, auth::Error, settings, wallet::Amount};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use sqlx::{Acquire, Sqlite, Transaction};

#[derive(Debug, PartialEq, Eq)]
pub enum SignupInvitationError {
    Required,
    Invalid,
    Unavailable,
}

impl From<sqlx::Error> for SignupInvitationError {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

impl Store {
    /// Finish a new signup inside its existing user-creation transaction.
    /// The canonical aff_code takes precedence over the old invitation_code field.
    pub async fn commit_signup_invitation(
        mut tx: Transaction<'_, Sqlite>,
        user: &str,
        aff_code: &str,
        invitation_code: &str,
    ) -> Result<(), SignupInvitationError> {
        let code = aff_code.trim();
        let code = if code.is_empty() {
            invitation_code.trim()
        } else {
            code
        };
        let policy = settings::affiliate(&mut tx).await?;
        let required=policy.affiliate_enabled && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM registration_settings WHERE name='invitation_code_enabled' AND value='true')").fetch_one(&mut *tx).await?;
        let time = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        if required {
            if code.is_empty() {
                tx.rollback().await?;
                return Err(SignupInvitationError::Required);
            }
            if bind(&mut tx, user, code, time).await.is_err() {
                tx.rollback().await?;
                return Err(SignupInvitationError::Invalid);
            }
        } else {
            // Profile bootstrap and optional binding each tolerate failure independently.
            let mut profile = tx.begin().await?;
            if detail::ensure_profile(&mut profile, user, time)
                .await
                .is_ok()
            {
                profile.commit().await?;
            } else {
                profile.rollback().await?;
            }
            if policy.affiliate_user_visible && !code.is_empty() {
                let mut optional = tx.begin().await?;
                if bind(&mut optional, user, code, time).await.is_ok() {
                    optional.commit().await?;
                } else {
                    optional.rollback().await?;
                }
            }
        }
        tx.commit().await?;
        Ok(())
    }
}

#[derive(Deserialize)]
struct Input {
    aff_code: Option<String>,
}

pub(super) enum Failure {
    Invalid,
    AlreadyBound,
    Cycle,
    Inactive,
    Disabled,
    Storage,
}

impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        Self::Storage
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, reason, message) = match self {
            Self::Invalid => (
                StatusCode::BAD_REQUEST,
                "AFFILIATE_CODE_INVALID",
                "invalid affiliate code",
            ),
            Self::AlreadyBound => (
                StatusCode::CONFLICT,
                "AFFILIATE_ALREADY_BOUND",
                "affiliate inviter already bound",
            ),
            Self::Cycle => (
                StatusCode::CONFLICT,
                "AFFILIATE_INVITE_CYCLE",
                "invitation relationship would create a cycle",
            ),
            Self::Inactive => (
                StatusCode::BAD_REQUEST,
                "AFFILIATE_INVITER_UNAVAILABLE",
                "inviter is unavailable",
            ),
            Self::Disabled => (
                StatusCode::NOT_FOUND,
                "FEATURE_DISABLED",
                "feature is disabled",
            ),
            Self::Storage => return Error::Unavailable.into_response(),
        };
        (
            status,
            Json(json!({"code":status.as_u16(),"message":message,"reason":reason})),
        )
            .into_response()
    }
}

#[derive(Default)]
struct Binding {
    bound: bool,
    already_bound: bool,
    rewards: [(Amount, bool); 2],
}

impl Binding {
    fn response(&self) -> Value {
        let reward =
            |(points, applied): (Amount, bool)| json!({"points":points.number(),"applied":applied});
        json!({"bound":self.bound,"already_bound":self.already_bound,
               "inviter_reward":reward(self.rewards[0]),"invitee_reward":reward(self.rewards[1])})
    }
}

pub(super) async fn validate_inviter(
    db: &mut SqliteConnection,
    user: &str,
    inviter: &str,
) -> Result<(), Failure> {
    if user == inviter {
        return Err(Failure::Invalid);
    }
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL AND status='active')",
    )
    .bind(inviter)
    .fetch_one(&mut *db)
    .await?;
    if !active {
        return Err(Failure::Inactive);
    }
    let cycle: bool = sqlx::query_scalar(
        "WITH RECURSIVE chain(id) AS (SELECT ?1 UNION SELECT a.inviter_id FROM chain
         JOIN user_affiliates a ON a.user_id=chain.id WHERE a.inviter_id IS NOT NULL)
         SELECT EXISTS(SELECT 1 FROM chain WHERE id=?2)",
    )
    .bind(inviter)
    .bind(user)
    .fetch_one(&mut *db)
    .await?;
    if cycle {
        return Err(Failure::Cycle);
    }
    Ok(())
}

/// Call inside the write transaction, only after validation and a change of parent.
pub(super) async fn change_parent(
    db: &mut SqliteConnection,
    user: &str,
    before: Option<&str>,
    after: Option<&str>,
    time: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE user_affiliates SET inviter_id=?1,inviter_bound_us=?2,updated_us=?3,
         binding_reward_version=max(binding_reward_version,1) WHERE user_id=?4",
    )
    .bind(after)
    .bind(after.map(|_| time))
    .bind(time)
    .bind(user)
    .execute(&mut *db)
    .await?;
    for (id, delta) in [(before, -1), (after, 1)] {
        if let Some(id) = id {
            sqlx::query(
                "UPDATE user_affiliates SET aff_count=max(0,aff_count+?),updated_us=? WHERE user_id=?",
            )
            .bind(delta)
            .bind(time)
            .bind(id)
            .execute(&mut *db)
            .await?;
        }
    }
    Ok(())
}

async fn bind(
    db: &mut SqliteConnection,
    user: &str,
    raw: &str,
    time: i64,
) -> Result<Binding, Failure> {
    let code = raw.trim().to_uppercase();
    if code.is_empty() {
        return Ok(Binding::default());
    }
    if !settings::affiliate(db).await?.affiliate_user_visible {
        return Err(Failure::Disabled);
    }
    if !code::valid(&code) {
        return Err(Failure::Invalid);
    }
    let profile = detail::ensure_profile(db, user, time)
        .await
        .map_err(|_| Failure::Storage)?;
    let inviter: Option<String> =
        sqlx::query_scalar("SELECT user_id FROM user_affiliates WHERE aff_code=?")
            .bind(code)
            .fetch_optional(&mut *db)
            .await?;
    if let Some(existing) = profile.inviter_id {
        if inviter.as_ref() == Some(&existing) {
            return Ok(Binding {
                bound: true,
                already_bound: true,
                ..Binding::default()
            });
        }
        return Err(Failure::AlreadyBound);
    }
    let inviter = inviter.ok_or(Failure::Invalid)?;
    validate_inviter(db, user, &inviter).await?;
    // A correction, removal or a previous binding cannot start a second reward cycle.
    let config = if profile.binding_reward_version > 0 {
        [Amount::default(); 2]
    } else {
        reward_config(db).await?
    };
    if config.iter().any(|points| *points > Amount::default()) {
        credit::check_imported_receipts(db)
            .await
            .map_err(|_| Failure::Storage)?;
    }
    change_parent(db, user, None, Some(&inviter), time).await?;
    let mut binding = Binding {
        bound: true,
        ..Binding::default()
    };
    for (side, (owner, kind)) in [
        (inviter.as_str(), "affiliate_binding_inviter_reward"),
        (user, "affiliate_binding_invitee_reward"),
    ]
    .into_iter()
    .enumerate()
    {
        let points = config[side];
        let applied = credit::credit(
            db,
            owner,
            credit::CreditSource::Binding { kind, source: user },
            points,
            time,
        )
        .await
        .map_err(|_| Failure::Storage)?;
        binding.rewards[side] = (points, applied);
    }
    Ok(binding)
}

pub(super) async fn submit(
    State(store): State<Store>,
    Extension(zone): Extension<Tz>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Error> {
    let mut db = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let user = match code::owner(&store, &mut db, &headers).await {
        Ok(user) => user,
        Err(response) => return Ok(response),
    };
    let input = serde_json::from_slice::<Input>(&body);
    let code = match input {
        Ok(Input {
            aff_code: Some(code),
        }) if !code.is_empty() => code,
        other => {
            let message = match other {
                Err(_) if body.is_empty() => "Invalid request: EOF",
                Err(_) => "Invalid request: invalid JSON for BindAffiliateCodeRequest",
                _ => {
                    "Invalid request: Key: 'BindAffiliateCodeRequest.AffCode' Error:Field validation for 'AffCode' failed on the 'required' tag"
                }
            };
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({"code":400,"message":message})),
            )
                .into_response());
        }
    };
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).with_timezone(&zone);
    let result = match bind(&mut db, &user, &code, now.timestamp_micros()).await {
        Ok(result) => result,
        Err(Failure::Storage) => return Err(Error::Unavailable),
        Err(failure) => {
            // Upstream initializes the caller's profile before looking up the invitation code.
            db.commit().await?;
            return Ok(failure.into_response());
        }
    };
    db.commit().await?;
    // A detail read failure must not undo a binding that the upstream already committed.
    let mut db = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let detail = detail::read(&mut db, &user, now, None).await?;
    db.commit().await?;
    Ok(Json(
        json!({"code":0,"message":"success","data":{"binding":result.response(),"detail":detail}}),
    )
    .into_response())
}
