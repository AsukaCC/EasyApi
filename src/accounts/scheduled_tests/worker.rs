use super::{clock, repo::Plan, stamp};
use crate::{
    Store,
    accounts::{Error, Result, connection_test},
    cron::Schedule,
};
use chrono::{DateTime, Timelike, Utc};
use chrono_tz::Tz;
use futures_util::{StreamExt, stream};
use serde_json::Value;
use sqlx::SqliteConnection;
use std::time::Duration;

#[derive(Clone)]
pub(in crate::accounts) struct Claim {
    plan: String,
    token: String,
    pub(in crate::accounts) recovery: Option<connection_test::RecoverySnapshot>,
}
impl Claim {
    pub(in crate::accounts) async fn authorize(
        &self,
        db: &mut SqliteConnection,
        account_id: &str,
    ) -> Result<()> {
        let live: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM scheduled_test_claims c
             JOIN scheduled_test_plans p ON p.id=c.plan_id
             JOIN managed_upstream_accounts a ON a.id=p.account_id
             WHERE c.plan_id=? AND c.token=? AND c.expires_at>unixepoch()
               AND p.enabled AND p.account_id=? AND a.deleted_at IS NULL)",
        )
        .bind(&self.plan)
        .bind(&self.token)
        .bind(account_id)
        .fetch_one(db)
        .await?;
        if live { Ok(()) } else { Err(Error::Denied) }
    }
}

async fn claim(store: &Store, id: &str, cutoff: &str) -> Result<Option<(Claim, Plan)>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let token = uuid::Uuid::new_v4().to_string();
    let taken = sqlx::query(
        "INSERT INTO scheduled_test_claims(plan_id,token,expires_at)
         SELECT id,?,unixepoch()+310 FROM scheduled_test_plans
         WHERE id=? AND enabled AND next_run_at COLLATE directory_time<=?
           AND account_id IN (SELECT id FROM managed_upstream_accounts WHERE deleted_at IS NULL)
           AND next_run_at!='0001-01-01T00:00:00Z'
         ON CONFLICT(plan_id) DO UPDATE SET token=excluded.token,expires_at=excluded.expires_at
         WHERE scheduled_test_claims.expires_at<=unixepoch()",
    )
    .bind(&token)
    .bind(id)
    .bind(cutoff)
    .execute(&mut *tx)
    .await?;
    if taken.rows_affected() == 0 {
        return Ok(None);
    }
    let p = super::repo::find(&mut tx, id)
        .await?
        .ok_or(Error::Storage)?;
    let claim = Claim {
        plan: p.id.clone(),
        token,
        recovery: p
            .auto_recover
            .then(connection_test::RecoverySnapshot::default),
    };
    tx.commit().await?;
    Ok(Some((claim, p)))
}

#[derive(Default)]
struct Outcome {
    text: String,
    error: String,
    complete: bool,
}

async fn probe(store: &Store, claim: &Claim, p: &Plan) -> Result<Outcome> {
    let mut response = connection_test::scheduled(
        store.clone(),
        claim.clone(),
        p.account_id.clone(),
        p.model_id.clone(),
    )
    .await?;
    // The internal SSE producer emits each complete event in one body frame.
    let filter = response
        .extensions_mut()
        .remove::<connection_test::HistoryFilter>();
    let mut events = response.into_body().into_data_stream();
    let mut outcome = Outcome::default();
    while let Some(chunk) = events.next().await {
        let chunk = chunk.map_err(|_| Error::Storage)?;
        let bytes = chunk.strip_prefix(b"data: ").ok_or(Error::Storage)?;
        let event: Value = serde_json::from_slice(bytes).map_err(|_| Error::Storage)?;
        match event["type"].as_str() {
            Some("content") => {
                let text = event["text"].as_str().unwrap_or_default();
                if outcome.text.len().saturating_add(text.len()) > store.8.response_read_limit() {
                    return Ok(Outcome {
                        error: "Account test response exceeded read limit".into(),
                        ..Outcome::default()
                    });
                }
                outcome.text.push_str(text);
            }
            Some("error") => {
                outcome.error = event["error"]
                    .as_str()
                    .unwrap_or("Account test failed")
                    .into()
            }
            Some("test_complete") => outcome.complete = event["success"] == true,
            _ => (),
        }
    }
    if filter.is_some_and(|filter| (filter.0)(&outcome.text) || (filter.0)(&outcome.error)) {
        return Ok(Outcome {
            error: "Upstream response contains credentials".into(),
            ..Outcome::default()
        });
    }
    if !outcome.complete && outcome.error.is_empty() {
        outcome.error = "Account test ended without a completion event".into();
    }
    Ok(outcome)
}

async fn finish(
    store: &Store,
    claim: &Claim,
    plan: &Plan,
    run: Outcome,
    started: DateTime<Utc>,
    latency: i64,
    zone: Tz,
) -> Result<()> {
    let now = clock();
    let finished = stamp(now);
    let next = Schedule::parse(&plan.cron_expression, zone)
        .ok_or(Error::Bad("invalid cron expression"))?
        .next(now)
        .map(stamp)
        .unwrap_or_else(|| "0001-01-01T00:00:00Z".into());
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    claim.authorize(&mut tx, &plan.account_id).await?;
    if run.error.is_empty()
        && let Some(snapshot) = &claim.recovery
    {
        snapshot.apply(&mut tx, store, &plan.account_id).await?;
    }
    sqlx::query("INSERT INTO scheduled_test_results(id,plan_id,status,response_text,error_message,latency_ms,started_at,finished_at,created_at)
                 VALUES(?,?,?,?,?,?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(&plan.id)
        .bind(if run.error.is_empty() {"success"} else {"failed"}).bind(run.text).bind(run.error)
        .bind(latency).bind(stamp(started)).bind(&finished).bind(&finished).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM scheduled_test_results WHERE plan_id=? AND id IN
                 (SELECT id FROM scheduled_test_results WHERE plan_id=? ORDER BY created_at COLLATE directory_time DESC,id DESC LIMIT -1 OFFSET ?)")
        .bind(&plan.id).bind(&plan.id).bind(plan.max_results.max(1)).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE scheduled_test_plans SET last_run_at=?,next_run_at=?,updated_at=? WHERE id=?",
    )
    .bind(&finished)
    .bind(next)
    .bind(&finished)
    .bind(&plan.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn run_one(store: &Store, zone: Tz, id: &str, cutoff: &str) -> Result<()> {
    let Some((claim, plan)) = claim(store, id, cutoff).await? else {
        return Ok(());
    };
    let started = clock();
    let timer = tokio::time::Instant::now();
    let outcome =
        match tokio::time::timeout(Duration::from_secs(185), probe(store, &claim, &plan)).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Outcome {
                error: "Failed to run account test".into(),
                ..Outcome::default()
            },
            Err(_) => Outcome {
                error: "ACCOUNT_TEST_TIMEOUT".into(),
                ..Outcome::default()
            },
        };
    finish(
        store,
        &claim,
        &plan,
        outcome,
        started,
        timer.elapsed().as_millis() as i64,
        zone,
    )
    .await
}

async fn scan(store: &Store, zone: Tz) -> Result<()> {
    let cutoff = stamp(clock());
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT p.id FROM scheduled_test_plans p JOIN managed_upstream_accounts a ON a.id=p.account_id AND a.deleted_at IS NULL LEFT JOIN scheduled_test_claims c ON c.plan_id=p.id
         WHERE p.enabled AND p.next_run_at COLLATE directory_time<=? AND p.next_run_at!='0001-01-01T00:00:00Z'
         AND (c.plan_id IS NULL OR c.expires_at<=unixepoch()) ORDER BY p.next_run_at COLLATE directory_time,p.id"
    ).bind(&cutoff).fetch_all(&store.0).await?;
    stream::iter(ids)
        .for_each_concurrent(10, |id| {
            let cutoff = &cutoff;
            async move {
                if let Err(e) = run_one(store, zone, &id, cutoff).await
                    && !matches!(e, Error::Denied)
                {
                    store.log_warning("account.scheduled_test", "Scheduled test result deferred");
                }
            }
        })
        .await;
    Ok(())
}

pub async fn run_scheduled_account_tests(store: &Store, zone: Tz) {
    // A slow catalogue provider must not hold up the original connection-test clock.
    tokio::join!(
        crate::accounts::fingerprint::run_queue(store, zone),
        every_minute(
            store,
            "account.model_fingerprint",
            "Fingerprint retention cleanup deferred",
            || crate::accounts::fingerprint::prune(store, clock())
        ),
        every_minute(
            store,
            "account.scheduled_test",
            "Scheduled account test scan deferred",
            || scan(store, zone)
        ),
        every_minute(
            store,
            "account.model_fingerprint",
            "Fingerprint schedule scan deferred",
            || crate::accounts::fingerprint::submit_due(store)
        )
    );
}
async fn every_minute<F>(
    store: &Store,
    component: &'static str,
    message: &'static str,
    scan: impl Fn() -> F,
) where
    F: std::future::Future<Output = Result<()>>,
{
    loop {
        let now = clock();
        let next_tick = now
            .with_second(10)
            .and_then(|t| t.with_nanosecond(0))
            .unwrap();
        let next_tick = if next_tick > now {
            next_tick
        } else {
            next_tick + chrono::Duration::minutes(1)
        };
        tokio::time::sleep((next_tick - now).to_std().unwrap_or_default()).await;
        if !matches!(
            tokio::time::timeout(Duration::from_secs(300), scan()).await,
            Ok(Ok(()))
        ) {
            store.log_warning(component, message);
        }
    }
}

#[cfg(test)]
mod tests;
