use super::{compact::Observation, *};
use crate::accounts::{dto::PrivateFields, record_change, weekly};
use chrono::{DateTime, SecondsFormat, Utc};
use sqlx::SqliteConnection;
use std::time::SystemTime;

// The proxy credentials and runtime state can change independently of the account envelope.
#[derive(sqlx::FromRow, PartialEq)]
pub(super) struct Account {
    pub platform: String,
    pub kind: String,
    pub envelope: Vec<u8>,
    pub proxy_id: Option<String>,
    pub parent_id: Option<String>,
    pub parent_envelope: Option<Vec<u8>>,
    proxy_tag: Option<Vec<u8>>,
    proxy_auth: Option<Vec<u8>>,
    status: String,
    schedulable: bool,
    pub cooling: bool,
    rate_limited_at: Option<i64>,
    rate_limit_reset_at: Option<i64>,
    temp_unschedulable_until: Option<i64>,
    overload_until: Option<i64>,
    fable_limit_until: Option<i64>,
}

pub(super) async fn load(db: &mut SqliteConnection, id: &str) -> Result<Option<Account>> {
    Ok(sqlx::query_as("SELECT a.platform,a.account_type kind,d.envelope,a.proxy_id,a.parent_account_id parent_id,pd.envelope parent_envelope,p.identity_tag proxy_tag,
        p.auth_sealed proxy_auth,d.status,d.schedulable,d.fingerprint_cooldown_until_us IS NOT NULL AS cooling,
        d.rate_limited_at,d.rate_limit_reset_at,d.temp_unschedulable_until,d.overload_until,d.fable_limit_until
        FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
        LEFT JOIN managed_upstream_accounts parent ON parent.id=a.parent_account_id AND parent.deleted_at IS NULL
            AND parent.parent_account_id IS NULL AND parent.platform='openai' AND parent.account_type='oauth'
        LEFT JOIN upstream_account_data pd ON pd.account_id=parent.id
        LEFT JOIN upstream_proxies p ON p.id=a.proxy_id AND p.deleted_at IS NULL
        WHERE a.id=? AND a.deleted_at IS NULL").bind(id).fetch_optional(db).await?)
}

// The response body can remain unpolled after the handler returns test_start.
pub(super) async fn ready_to_send(
    store: &Store,
    actor: &super::ProbeActor,
    id: &str,
    expected: &Account,
) -> Result<bool> {
    let mut tx = store.0.begin().await?;
    actor.authorize(&mut tx, id).await?;
    let current = load(&mut tx, id).await?;
    tx.commit().await?;
    Ok(!expected.cooling && current.as_ref() == Some(expected))
}

pub(super) async fn pause_after_token_failure(
    store: &Store,
    who: &ProbeActor,
    id: &str,
    expected: &Account,
) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    who.authorize(&mut tx, id).await?;
    if load(&mut tx, id).await?.as_ref() != Some(expected) {
        return Err(super::super::Error::Bad(
            "Account changed during credential refresh",
        ));
    }
    let now: i64 = sqlx::query_scalar("SELECT unixepoch()")
        .fetch_one(&mut *tx)
        .await?;
    let until = now + 600;
    if expected
        .temp_unschedulable_until
        .is_some_and(|active| active >= until)
    {
        return Ok(());
    }
    let mut fields = crypto::open(&store.1, id, &expected.envelope)?;
    fields.temp_unschedulable_reason = json!({
        "until_unix":until, "triggered_at_unix":now,
        "error_message":"token refresh failed on request path"
    })
    .to_string();
    sqlx::query(
        "UPDATE upstream_account_data SET envelope=?,temp_unschedulable_until=?,
        updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?",
    )
    .bind(crypto::seal(&store.1, id, &fields)?)
    .bind(until)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    record_change(&mut tx, id).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn observe_oauth_headers(
    store: &Store,
    who: &super::ProbeActor,
    id: &str,
    account: &mut Account,
    headers: &HeaderMap,
) -> Result<bool> {
    let now = DateTime::<Utc>::from(SystemTime::now()).timestamp();
    let (windows, _) = crate::accounts::openai_health::quota::codex(headers, now);
    if windows.is_empty() {
        return Ok(true);
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    who.authorize(&mut tx, id).await?;
    if load(&mut tx, id).await?.as_ref() != Some(account) {
        return Ok(false);
    }
    crate::accounts::openai_quota::save_snapshot(store, &mut tx, id, windows).await?;
    let updated = load(&mut tx, id)
        .await?
        .ok_or(super::super::Error::AccountNotFound)?;
    tx.commit().await?;
    *account = updated;
    Ok(true)
}

pub(super) async fn save(
    store: &Store,
    who: &super::ProbeActor,
    id: &str,
    initial: &Account,
    obs: &Observation,
    mode: Mode,
) -> Result<bool> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    who.authorize(&mut tx, id).await?;
    if load(&mut tx, id).await?.as_ref() != Some(initial) {
        return Ok(false);
    }
    if mode != Mode::Compact && obs.status == Some(200) {
        who.success(&mut tx, store, id).await?;
        tx.commit().await?;
        return Ok(true);
    }
    let failed_auth = obs.status == Some(401);
    if mode != Mode::Compact && !failed_auth && obs.reset.is_none() && obs.plan.is_none() {
        return Ok(true);
    }
    let mut fields: PrivateFields = crypto::open(&store.1, id, &initial.envelope)?;
    let now = DateTime::<Utc>::from(SystemTime::now());
    if mode == Mode::Compact {
        let extra = fields.extra.get_or_insert_with(serde_json::Map::new);
        extra.extend(obs.windows.clone());
        extra.insert(
            "openai_compact_checked_at".into(),
            json!(now.to_rfc3339_opts(SecondsFormat::Secs, true)),
        );
        extra.insert("openai_compact_last_status".into(), json!(obs.status));
        extra.insert(
            "openai_compact_last_error".into(),
            json!(obs.stored_error()),
        );
        if let Some(supported) = obs.supported {
            extra.insert("openai_compact_supported".into(), supported.into());
        }
    }
    if failed_auth {
        fields.error_message = if matches!(mode, Mode::Claude | Mode::TypeSafe) {
            obs.message.clone()
        } else {
            "Authentication failed (401)".into()
        };
    }
    let clear_error =
        matches!(who, ProbeActor::Admin(_)) && obs.reset.is_some() && initial.status == "error";
    if clear_error {
        fields.error_message.clear();
    }
    let tag = if initial.platform == "openai"
        && initial.parent_id.is_none()
        && let Some(plan) = obs.plan.as_deref()
    {
        super::super::openai_health::quota::save_plan(
            &mut tx,
            store,
            id,
            &initial.kind,
            &mut fields.credentials,
            plan,
        )
        .await?
    } else {
        None
    };
    let updated:String=sqlx::query_scalar("UPDATE upstream_account_data SET envelope=?1,credential_tag=coalesce(?2,credential_tag),
        status=CASE WHEN ?3 THEN 'error' WHEN ?4 THEN 'active' ELSE status END,schedulable=CASE WHEN ?3 THEN 0 ELSE schedulable END,
        rate_limited_at=CASE WHEN ?5 IS NOT NULL THEN ?6 ELSE rate_limited_at END,rate_limit_reset_at=coalesce(?5,rate_limit_reset_at),
        updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?7 RETURNING updated_at")
        .bind(crypto::seal(&store.1,id,&fields)?).bind(tag).bind(failed_auth).bind(clear_error)
        .bind(obs.reset).bind(now.timestamp()).bind(id).fetch_one(&mut *tx).await?;
    weekly::save(&mut tx, id, fields.extra.as_ref(), &updated).await?;
    if obs.success() {
        who.success(&mut tx, store, id).await?;
    }
    record_change(&mut tx, id).await?;
    tx.commit().await?;
    Ok(true)
}

pub(super) async fn observe_grok(
    store: &Store,
    who: &super::ProbeActor,
    id: &str,
    account: &mut Account,
    obs: &crate::accounts::grok_quota::Report,
) -> Result<bool> {
    let mut fields = crypto::open(&store.1, id, &account.envelope)?;
    let changes = obs.changes(
        account.kind == "oauth",
        &fields,
        account.rate_limited_at.zip(account.rate_limit_reset_at),
    );
    if changes.rate.is_none()
        && changes.temp.is_none()
        && !changes.clear_rate
        && changes.snapshot.is_none()
    {
        return Ok(true);
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    who.authorize(&mut tx, id).await?;
    if load(&mut tx, id).await?.as_ref() != Some(account) {
        return Ok(false);
    }
    if let Some(snapshot) = changes.snapshot {
        fields
            .extra
            .get_or_insert_with(Default::default)
            .insert("grok_usage_snapshot".into(), snapshot.into());
    }
    let until = changes.temp.map(|(end, reason)| {
        fields.temp_unschedulable_reason = reason.into();
        account.temp_unschedulable_until.unwrap_or(end).max(end)
    });
    let extend = changes
        .rate
        .filter(|&end| account.rate_limit_reset_at.is_none_or(|old| end > old));
    let updated: String = sqlx::query_scalar(
        "UPDATE upstream_account_data SET envelope=?1,
        rate_limited_at=CASE WHEN ?2 THEN NULL WHEN ?3 IS NOT NULL THEN ?4 ELSE rate_limited_at END,
        rate_limit_reset_at=CASE WHEN ?2 THEN NULL ELSE coalesce(?3,rate_limit_reset_at) END,
        temp_unschedulable_until=coalesce(?5,temp_unschedulable_until),
        updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?6 RETURNING updated_at",
    )
    .bind(crypto::seal(&store.1, id, &fields)?)
    .bind(changes.clear_rate)
    .bind(extend)
    .bind(obs.now)
    .bind(until)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("UPDATE upstream_account_data SET subscription_tier=? WHERE account_id=?")
        .bind(crate::accounts::tiers::resolve("grok", &fields, &updated))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    weekly::save(&mut tx, id, fields.extra.as_ref(), &updated).await?;
    record_change(&mut tx, id).await?;
    let updated = load(&mut tx, id)
        .await?
        .ok_or(super::super::Error::AccountNotFound)?;
    tx.commit().await?;
    *account = updated;
    Ok(true)
}
