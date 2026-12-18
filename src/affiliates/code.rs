use crate::{Store, auth::Error, settings::affiliate, usage_history::midnight};
use axum::{
    Extension, Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Datelike, Months, SecondsFormat, Utc};
use chrono_tz::Tz;
use serde_json::json;
use sqlx::SqliteConnection;

pub(super) const LIMIT: i64 = 3;
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub(super) fn valid(code: &str) -> bool {
    (4..=32).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

pub(super) fn random_code() -> Result<String, Error> {
    let mut bytes = [0; 12];
    getrandom::fill(&mut bytes).map_err(|_| Error::Unavailable)?;
    Ok(bytes
        .into_iter()
        .map(|b| char::from(ALPHABET[usize::from(b) % ALPHABET.len()]))
        .collect())
}

async fn replace_code(
    db: &mut SqliteConnection,
    user: &str,
    period: i64,
    now: i64,
) -> Result<Option<(String, i64)>, Error> {
    for _ in 0..12 {
        let code = random_code()?;
        let result = sqlx::query_scalar::<_, i64>(
            "INSERT INTO user_affiliates(user_id, aff_code, regeneration_period_us,
                 aff_code_regeneration_count, created_us, updated_us)
             VALUES (?1, ?2, ?3, 1, ?4, ?4)
             ON CONFLICT(user_id) DO UPDATE SET aff_code=excluded.aff_code,
                 aff_code_custom=0, updated_us=excluded.updated_us, regeneration_period_us=?3,
                 aff_code_regeneration_count=CASE WHEN regeneration_period_us=?3
                     THEN aff_code_regeneration_count+1 ELSE 1 END
             WHERE regeneration_period_us IS NOT ?3 OR aff_code_regeneration_count < ?5
             RETURNING aff_code_regeneration_count",
        )
        .bind(user)
        .bind(&code)
        .bind(period)
        .bind(now)
        .bind(LIMIT)
        .fetch_optional(&mut *db)
        .await;
        match result {
            Ok(used) => return Ok(used.map(|n| (code, n))),
            Err(sqlx::Error::Database(error)) if error.is_unique_violation() => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(Error::Unavailable)
}

pub(super) async fn owner(
    store: &Store,
    db: &mut SqliteConnection,
    headers: &HeaderMap,
) -> Result<String, Response> {
    let (user, role) = store
        .panel_owner_role_on(db, headers)
        .await
        .map_err(IntoResponse::into_response)?;
    let policy = affiliate(db)
        .await
        .map_err(|err| Error::from(err).into_response())?;
    if role != "admin" && !policy.affiliate_user_visible {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({"code":404,"message":"Feature is disabled"})),
        )
            .into_response());
    }
    if !policy.affiliate_enabled {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({"code":404,"message":"feature is disabled","reason":"FEATURE_DISABLED"})),
        )
            .into_response());
    }
    Ok(user)
}

pub(super) fn month(now: DateTime<Tz>) -> Result<(i64, String), Error> {
    let zone = now.timezone();
    let first = now.date_naive().with_day(1).ok_or(Error::Unavailable)?;
    let next = first
        .checked_add_months(Months::new(1))
        .ok_or(Error::Unavailable)?;
    let reset = DateTime::from_timestamp_micros(midnight(next, zone))
        .ok_or(Error::Unavailable)?
        .with_timezone(&zone)
        .to_rfc3339_opts(SecondsFormat::Secs, true);
    Ok((midnight(first, zone), reset))
}

pub(super) async fn regenerate(
    State(store): State<Store>,
    Extension(zone): Extension<Tz>,
    headers: HeaderMap,
) -> Result<Response, Error> {
    let mut db = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let user = match owner(&store, &mut db, &headers).await {
        Ok(user) => user,
        Err(response) => return Ok(response),
    };
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).with_timezone(&zone);
    let (period, reset) = month(now)?;
    let Some((code, used)) = replace_code(&mut db, &user, period, now.timestamp_micros()).await?
    else {
        return Ok((StatusCode::TOO_MANY_REQUESTS,Json(json!({"code":429,
            "reason":"AFFILIATE_CODE_REGENERATION_LIMIT","message":"monthly affiliate code regeneration limit reached",
            "metadata":{"limit":LIMIT.to_string(),"reset_at":reset}}))).into_response());
    };
    db.commit().await?;
    Ok(
        Json(json!({"code":0,"message":"success","data":{"aff_code":code,
        "used":used,"remaining":LIMIT-used,"limit":LIMIT,"reset_at":reset}}))
        .into_response(),
    )
}
