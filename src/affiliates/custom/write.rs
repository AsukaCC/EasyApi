use super::*;

#[derive(Default, Deserialize)]
struct Update {
    aff_code: Option<String>,
    aff_rebate_rate_percent: Option<Number>,
    clear_rebate_rate: Option<bool>,
}
#[derive(Deserialize)]
struct Batch {
    user_ids: Vec<String>,
    aff_rebate_rate_percent: Option<Number>,
    clear: Option<bool>,
}

fn id(raw: &str) -> Result<String> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|u| u.to_string())
        .map_err(|_| bad("Invalid user_id"))
}

fn rate(n: &Number) -> Result<String> {
    let invalid = || {
        Fault::Http(
            StatusCode::BAD_REQUEST,
            "INVALID_RATE",
            "rebate rate out of range",
        )
    };
    let d = Decimal::magnitude(n).ok_or_else(invalid)?;
    if !d.digits.is_empty()
        && (n.as_str().starts_with('-') || d.point > 3 || d.point == 3 && d.digits != "1")
    {
        return Err(invalid());
    }
    // The source column is NUMERIC(5,2); validate the unrounded percentage first.
    let cents = d.units(2).ok_or_else(invalid)?;
    Ok(format!("{}.{:02}", cents / 100, cents % 100))
}

fn now_us() -> i64 {
    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}

async fn begin_write(
    store: &Store,
    actor: &AdminCredential,
) -> Result<Transaction<'static, Sqlite>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let admin = actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &admin).await? {
        return Err(Fault::Compliance);
    }
    Ok(tx)
}
async fn set_code(db: &mut SqliteConnection, user: &str, raw: &str, now: i64) -> Result<()> {
    let code = raw.trim().to_uppercase();
    if !code::valid(&code) {
        return Err(Fault::Http(
            StatusCode::BAD_REQUEST,
            "AFFILIATE_CODE_INVALID",
            "invalid affiliate code",
        ));
    }
    detail::ensure_profile(db, user, now).await?;
    let result = sqlx::query(
        "UPDATE user_affiliates SET aff_code=?,aff_code_custom=1,updated_us=? WHERE user_id=?",
    )
    .bind(code)
    .bind(now)
    .bind(user)
    .execute(db)
    .await;
    match result {
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(Fault::Http(
            StatusCode::CONFLICT,
            "AFFILIATE_CODE_TAKEN",
            "affiliate code already in use",
        )),
        result => {
            result?;
            Ok(())
        }
    }
}

async fn set_rate(
    db: &mut SqliteConnection,
    user: &str,
    value: Option<&str>,
    now: i64,
) -> Result<()> {
    detail::ensure_profile(db, user, now).await?;
    sqlx::query(
        "UPDATE user_affiliates SET aff_rebate_rate_percent=?,updated_us=? WHERE user_id=?",
    )
    .bind(value)
    .bind(now)
    .bind(user)
    .execute(db)
    .await?;
    Ok(())
}
pub(in crate::affiliates) async fn update(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    body: Bytes,
) -> Result<Response> {
    let mut tx = begin_write(&store, &actor).await?;
    let user = id(&raw)?;
    let input = serde_json::from_slice::<Option<Update>>(&body)
        .map_err(|_| bad("Invalid request: invalid affiliate settings"))?
        .unwrap_or_default();
    let has_rate = input.clear_rebate_rate == Some(true) || input.aff_rebate_rate_percent.is_some();
    if let Some(code) = input.aff_code {
        set_code(&mut tx, &user, &code, now_us()).await?;
        // Upstream commits the code before validating the independent rate change.
        if has_rate {
            tx.commit().await?;
            tx = begin_write(&store, &actor).await?;
        }
    }
    if has_rate {
        let value = if input.clear_rebate_rate == Some(true) {
            None
        } else {
            input
                .aff_rebate_rate_percent
                .as_ref()
                .map(rate)
                .transpose()?
        };
        set_rate(&mut tx, &user, value.as_deref(), now_us()).await?;
    }
    tx.commit().await?;
    Ok(success(json!({"user_id":user})))
}

async fn reset_profile(db: &mut SqliteConnection, user: &str) -> Result<()> {
    let now = now_us();
    detail::ensure_profile(db, user, now).await?;
    for _ in 0..12 {
        let result=sqlx::query("UPDATE user_affiliates SET aff_code=?,aff_code_custom=0,aff_rebate_rate_percent=NULL,updated_us=? WHERE user_id=?")
            .bind(code::random_code()?).bind(now).bind(user).execute(&mut *db).await;
        match result {
            Ok(_) => return Ok(()),
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(auth::Error::Unavailable.into())
}
pub(in crate::affiliates) async fn reset(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response> {
    let mut tx = begin_write(&store, &actor).await?;
    let user = id(&raw)?;
    reset_profile(&mut tx, &user).await?;
    tx.commit().await?;
    Ok(success(json!({"user_id":user})))
}
pub(in crate::affiliates) async fn batch(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Bytes,
) -> Result<Response> {
    let mut tx = begin_write(&store, &actor).await?;
    let input: Batch = serde_json::from_slice(&body).map_err(|_| {
        bad("Invalid request: user_ids and a valid rate or clear flag are required")
    })?;
    if input.user_ids.is_empty() {
        return Err(bad("user_ids cannot be empty"));
    }
    let value = if input.clear == Some(true) {
        None
    } else {
        Some(rate(input.aff_rebate_rate_percent.as_ref().ok_or_else(
            || bad("aff_rebate_rate_percent is required unless clear=true"),
        )?)?)
    };
    let count = input.user_ids.len();
    let now = now_us();
    for raw in input.user_ids.iter().filter(|s| !s.is_empty()) {
        let user = uuid::Uuid::parse_str(raw)
            .map_err(|_| auth::Error::Unavailable)?
            .to_string();
        set_rate(&mut tx, &user, value.as_deref(), now).await?;
    }
    tx.commit().await?;
    Ok(success(json!({"affected":count})))
}

/// Both keys are required. Only explicit null may detach an inviter.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InviterChange {
    expected_inviter_id: Value,
    inviter_id: Value,
}

fn parent_id(raw: &Value) -> Result<Option<&str>> {
    match raw {
        Value::Null => Ok(None),
        Value::String(id) if !id.trim().is_empty() && id.len() <= 128 => Ok(Some(id)),
        _ => Err(bad("Invalid inviter ID")),
    }
}

async fn correct_inviter(
    db: &mut SqliteConnection,
    user: &str,
    change: &InviterChange,
) -> Result<Response> {
    use crate::affiliates::bind;

    let expected = parent_id(&change.expected_inviter_id)?;
    let next = parent_id(&change.inviter_id)?;
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT a.inviter_id FROM users u LEFT JOIN user_affiliates a ON a.user_id=u.id
         WHERE u.id=? AND u.deleted_at IS NULL",
    )
    .bind(user)
    .fetch_optional(&mut *db)
    .await?;
    let (previous,) = row.ok_or(Fault::Http(
        StatusCode::NOT_FOUND,
        "USER_NOT_FOUND",
        "user not found",
    ))?;
    let current = previous.as_deref();
    if current == next {
        return Ok(success(json!({"inviter_id":current,"changed":false})));
    }
    if current != expected {
        return Err(Fault::Http(
            StatusCode::CONFLICT,
            "AFFILIATE_INVITER_CHANGED",
            "inviter has changed",
        ));
    }
    let now = now_us();
    if let Some(parent) = next {
        if let Err(failure) = bind::validate_inviter(db, user, parent).await {
            // No writes have happened yet. Use the same error contract as self-service.
            return Ok(failure.into_response());
        }
        detail::ensure_profile(db, parent, now).await?;
    }
    detail::ensure_profile(db, user, now).await?;
    bind::change_parent(db, user, current, next, now).await?;
    Ok(success(json!({"inviter_id":next,"changed":true})))
}

pub(in crate::affiliates) async fn update_inviter(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    body: Bytes,
) -> Result<Response> {
    let mut tx = begin_write(&store, &actor).await?;
    let user = id(&raw)?;
    let input = serde_json::from_slice(&body).map_err(|_| bad("Invalid inviter change"))?;
    let response = correct_inviter(&mut tx, &user, &input).await?;
    tx.commit().await?;
    Ok(response)
}
