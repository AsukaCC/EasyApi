use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy)]
pub(super) enum Origin<'a> {
    Admin(&'a AdminCredential),
    Background(&'a AtomicBool),
}
impl Origin<'_> {
    async fn check(self, db: &mut SqliteConnection) -> RepairResult<()> {
        if let Self::Admin(actor) = self {
            authorize(db, actor).await.map_err(Failure::Access)?;
        }
        Ok(())
    }
    pub(super) fn halted(self) -> bool {
        matches!(self,Self::Background(tripped) if tripped.load(Ordering::Acquire))
    }
    fn eligible(self, current: &Current) -> bool {
        matches!(self, Self::Admin(_))
            || (!text(&current.fields.credentials, "refresh_token").is_empty()
                && !worker::in_cooldown(&current.fields, current.until, now()))
    }
}

pub(super) enum Outcome {
    Refreshed,
    Blocked,
    Rejected,
    Skipped,
    Failed,
    ProviderFailure,
}
pub(super) enum Failure {
    Access(ErrorResponse),
    Store,
}
impl From<Error> for Failure {
    fn from(_: Error) -> Self {
        Self::Store
    }
}
impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        Self::Store
    }
}
type RepairResult<T> = std::result::Result<T, Failure>;

struct Current {
    fields: dto::PrivateFields,
    account: Account,
    until: Option<i64>,
}
#[derive(sqlx::FromRow)]
struct CurrentRow {
    #[sqlx(flatten)]
    account: Account,
    until: Option<i64>,
}
impl Candidate {
    // Called in the same transaction as the mutation or the preflight before an exchange.
    async fn current(&self, db: &mut SqliteConnection, store: &Store) -> Result<Option<Current>> {
        let sql = format!(
            "SELECT a.platform,a.account_type AS kind,a.proxy_id,a.parent_account_id,d.envelope,d.temp_unschedulable_until AS until {CANDIDATES} AND a.id=?"
        );
        let Some(CurrentRow { account, until }) = sqlx::query_as::<_, CurrentRow>(&sql)
            .bind(&self.id)
            .fetch_optional(db)
            .await?
        else {
            return Ok(None);
        };
        let fields = crypto::open(&store.1, &self.id, &account.envelope)?;
        if self.proxy != account.proxy_id
            || self.tag != crypto::credential_tag(&store.1, "grok", "oauth", &fields.credentials)?
        {
            return Ok(None);
        }
        Ok(Some(Current {
            fields,
            account,
            until,
        }))
    }
}

async fn block(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    mut fields: dto::PrivateFields,
    message: &str,
) -> Result<()> {
    fields.error_message = message.into();
    sqlx::query("UPDATE upstream_account_data SET status='error',schedulable=0,envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?")
        .bind(crypto::seal(&store.1,id,&fields)?).bind(id).execute(&mut *db).await?;
    record_change(db, id).await
}

pub(super) async fn apply(
    store: &Store,
    origin: Origin<'_>,
    candidate: &Candidate,
    window: i64,
    connection: tokio::sync::watch::Sender<()>,
) -> RepairResult<Outcome> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    origin.check(&mut tx).await?;
    let Some(current) = candidate.current(&mut tx, store).await? else {
        return Ok(Outcome::Skipped);
    };
    if connection.is_closed() || origin.halted() || !origin.eligible(&current) {
        return Ok(Outcome::Skipped);
    }
    if candidate.reason == Reason::MissingRefreshToken && matches!(origin, Origin::Admin(_)) {
        block(
            &mut tx,
            store,
            &candidate.id,
            current.fields,
            "Grok OAuth credential reconciliation: missing refresh token",
        )
        .await?;
        tx.commit().await?;
        return Ok(Outcome::Blocked);
    }
    if current.account.parent_account_id.is_some()
        || !due_with_window(&candidate.id, &current.fields.credentials, now(), window)
    {
        return Ok(Outcome::Skipped);
    }
    let original_until = current.until;
    let mut attempt = match Attempt::start(
        store,
        &mut tx,
        &candidate.id,
        current.account,
        current.fields,
    )
    .await
    {
        Ok(attempt) => attempt,
        Err(Error::ProxyFailure(StatusCode::CONFLICT, "ACCOUNT_REFRESH_IN_PROGRESS", _)) => {
            return Ok(Outcome::Skipped);
        }
        Err(Error::ProxyFailure(_, "GROK_OAUTH_PROXY_NOT_FOUND", _)) => return Ok(Outcome::Failed),
        Err(e) => return Err(e.into()),
    };
    tx.commit().await?;
    let result = rotate_candidate(
        store,
        origin,
        candidate,
        &mut attempt,
        original_until,
        &connection,
    )
    .await;
    if attempt.lease.armed {
        attempt.lease.cleanup().await?;
    }
    result
}

fn now() -> i64 {
    DateTime::<Utc>::from(SystemTime::now()).timestamp()
}

async fn verify(
    db: &mut SqliteConnection,
    store: &Store,
    origin: Origin<'_>,
    candidate: &Candidate,
    attempt: &Attempt,
) -> RepairResult<Option<Current>> {
    origin.check(db).await?;
    let owned:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM account_refresh_attempts WHERE account_id=? AND attempt_id=? AND expires_at>unixepoch())")
        .bind(&candidate.id).bind(&attempt.lease.key).fetch_one(&mut *db).await?;
    if !owned {
        return Ok(None);
    }
    let Some(current) = candidate.current(db, store).await? else {
        return Ok(None);
    };
    if current.account.parent_account_id.is_some() {
        return Ok(None);
    }
    if let Some(pid) = &current.account.proxy_id
        && proxies::oauth_proxy_url(db, &store.1, pid).await? != attempt.proxy_url
    {
        return Ok(None);
    }
    Ok(Some(current))
}

async fn rotate_candidate(
    store: &Store,
    origin: Origin<'_>,
    candidate: &Candidate,
    attempt: &mut Attempt,
    original_until: Option<i64>,
    connection: &tokio::sync::watch::Sender<()>,
) -> RepairResult<Outcome> {
    let original = &attempt.original.credentials;
    let mut outcome = Err(Rejection::Transient);
    let gate = &store.8.grok_refresh;
    for retry in 0..gate.attempts {
        if origin.halted() {
            return Ok(Outcome::Skipped);
        }
        if retry > 0 {
            let percent = 75 + id_hash(&candidate.id).wrapping_add(retry * 17) % 51;
            let wait =
                (gate.backoff * (1 << (retry - 1)) * percent / 100).min(Duration::from_secs(30));
            tokio::select! {
                _ = connection.closed() => return Ok(Outcome::Skipped),
                _ = tokio::time::sleep(wait) => {}
            }
        }
        let deadline = tokio::time::Instant::now() + gate.timeout;
        let _slot = tokio::select! {
            _ = connection.closed() => return Ok(Outcome::Skipped),
            slot = tokio::time::timeout_at(deadline, gate.acquire()) => match slot { Ok(slot) => slot, Err(_) => continue }
        };
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let Some(current) = verify(&mut tx, store, origin, candidate, attempt).await? else {
            return Ok(Outcome::Skipped);
        };
        if origin.halted() || !origin.eligible(&current) {
            return Ok(Outcome::Skipped);
        }
        sqlx::query("UPDATE account_refresh_attempts SET expires_at=unixepoch()+900 WHERE account_id=? AND attempt_id=?").bind(&candidate.id).bind(&attempt.lease.key).execute(&mut *tx).await?;
        tx.commit().await?;
        let Some(timeout) = deadline
            .checked_duration_since(tokio::time::Instant::now())
            .filter(|d| !d.is_zero())
        else {
            continue;
        };
        if connection.is_closed() || origin.halted() {
            return Ok(Outcome::Skipped);
        }
        match exchange_classified(
            &attempt.client,
            text(original, "refresh_token"),
            text(original, "client_id"),
            timeout,
        )
        .await
        {
            Ok(info) => {
                outcome = Ok(credentials(info, original)?);
                break;
            }
            Err(failure) if failure.kind != Rejection::Transient => {
                outcome = Err(failure.kind);
                break;
            }
            Err(_) => {}
        }
    }

    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let Some(mut current) = verify(&mut tx, store, origin, candidate, attempt).await? else {
        return Ok(Outcome::Skipped);
    };
    if connection.is_closed() && outcome.is_err() {
        return Ok(Outcome::Skipped);
    }
    let id = &candidate.id;
    let result = match outcome {
        Ok(mut patch) => {
            patch.insert(
                "_token_version".into(),
                DateTime::<Utc>::from(SystemTime::now())
                    .timestamp_millis()
                    .into(),
            );
            let same_grant = super::super::same_grant(&current.fields.credentials, &patch);
            current.fields.credentials.extend(patch);
            clear_refreshed_reauth(&attempt.original, &mut current.fields);
            if current.until == original_until
                && current.until.is_some_and(|end| end > now())
                && current.fields.temp_unschedulable_reason
                    == attempt.original.temp_unschedulable_reason
            {
                sqlx::query("UPDATE upstream_account_data SET temp_unschedulable_until=NULL WHERE account_id=?").bind(id).execute(&mut *tx).await?;
                current.fields.temp_unschedulable_reason.clear();
            }
            super::super::persist_rotation(&mut tx, store, id, &mut current.fields, same_grant)
                .await?;
            Outcome::Refreshed
        }
        Err(Rejection::Account) => {
            block(
                &mut tx,
                store,
                id,
                current.fields,
                "Token refresh failed (non-retryable): Grok OAuth credential rejected",
            )
            .await?;
            Outcome::Rejected
        }
        Err(Rejection::Provider) => Outcome::ProviderFailure,
        Err(Rejection::Transient) => {
            let deadline = now() + 600;
            if current.until.is_some_and(|end| end >= deadline) {
                Outcome::Skipped
            } else {
                current.fields.temp_unschedulable_reason =
                    "token refresh retry exhausted: Grok OAuth request failed".into();
                sqlx::query("UPDATE upstream_account_data SET temp_unschedulable_until=?,envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?")
                    .bind(deadline).bind(crypto::seal(&store.1,id,&current.fields)?).bind(id).execute(&mut *tx).await?;
                record_change(&mut tx, id).await?;
                Outcome::Failed
            }
        }
    };
    if !attempt.lease.release_on(&mut tx).await? {
        return Ok(Outcome::Skipped);
    }
    tx.commit().await?;
    attempt.lease.disarm();
    Ok(result)
}
