//! Paid Messages searches share provider credentials with settings, but reserve quota per attempt.
use super::{Hit, provider, repo};
use crate::{Store, proxies::ForwardProxy};
use chrono::{DateTime, Datelike, Days, Months, Utc};
use rand::random;

pub(crate) enum Failure {
    Storage,
    Unavailable,
    AccountProxy,
    Cancelled,
}

fn expiry(now: DateTime<Utc>, subscription: Option<i64>) -> i64 {
    let fallback = || now.timestamp_millis() + 32 * 86_400_000;
    let Some(start) = subscription
        .filter(|t| *t != 0)
        .and_then(|t| DateTime::from_timestamp(t, 0))
    else {
        return fallback();
    };
    let months = ((now.year() - start.year()) * 12 + now.month() as i32 - start.month() as i32)
        .max(0) as u32;
    let midnight = start.date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc();
    let next = midnight
        .checked_add_months(Months::new(months))
        .filter(|t| *t > now)
        .or_else(|| midnight.checked_add_months(Months::new(months + 1)));
    next.and_then(|t| t.checked_add_days(Days::new(1)))
        .map_or_else(fallback, |t| t.timestamp_millis())
}

enum Reservation {
    Skip,
    Unlimited,
    Limited(String),
}

async fn reserve(store: &Store, p: &repo::Candidate) -> Result<Reservation, sqlx::Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let now: DateTime<Utc> = std::time::SystemTime::now().into();
    let ms = now.timestamp_millis();
    sqlx::query("DELETE FROM web_search_proxy_cooldowns WHERE until_ms<=?")
        .bind(ms)
        .execute(&mut *tx)
        .await?;
    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM web_search_proxy_cooldowns WHERE proxy_id=?)",
    )
    .bind(&p.proxy_id)
    .fetch_one(&mut *tx)
    .await?;
    let slot = if blocked {
        Reservation::Skip
    } else if p.limit <= 0 {
        Reservation::Unlimited
    } else {
        sqlx::query("DELETE FROM web_search_quota WHERE kind=? AND expires_ms<=?")
            .bind(&p.kind)
            .bind(ms)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM web_search_reservations WHERE kind=? AND deadline_ms<=?")
            .bind(&p.kind)
            .bind(ms)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO web_search_quota(kind,used,expires_ms) VALUES(?,0,?) ON CONFLICT(kind) DO UPDATE SET expires_ms=coalesce(expires_ms,excluded.expires_ms)")
            .bind(&p.kind).bind(expiry(now,p.subscribed_at)).execute(&mut *tx).await?;
        let id = uuid::Uuid::new_v4().to_string();
        let saved=sqlx::query("INSERT INTO web_search_reservations(id,kind,deadline_ms) SELECT ?,kind,? FROM web_search_quota q WHERE kind=? AND used < ? - (SELECT count(*) FROM web_search_reservations r WHERE r.kind=q.kind)")
            .bind(&id).bind(ms+120_000).bind(&p.kind).bind(p.limit).execute(&mut *tx).await?;
        if saved.rows_affected() == 1 {
            Reservation::Limited(id)
        } else {
            Reservation::Skip
        }
    };
    tx.commit().await?;
    Ok(slot)
}

pub(crate) struct Completed {
    pub hits: Vec<Hit>,
    slot: Reservation,
}

impl Completed {
    pub(crate) async fn confirm(&self, db: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
        if let Reservation::Limited(id) = &self.slot {
            // A concurrent administrative reset may already have removed this reservation.
            let kind: Option<String> =
                sqlx::query_scalar("DELETE FROM web_search_reservations WHERE id=? RETURNING kind")
                    .bind(id)
                    .fetch_optional(&mut *db)
                    .await?;
            if let Some(kind) = kind {
                sqlx::query("UPDATE web_search_quota SET used=used+1 WHERE kind=?")
                    .bind(kind)
                    .execute(db)
                    .await?;
            }
        }
        Ok(())
    }
}

async fn release(
    store: &Store,
    slot: Reservation,
    failed_proxy: Option<&str>,
) -> Result<(), sqlx::Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Reservation::Limited(id) = slot {
        sqlx::query("DELETE FROM web_search_reservations WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(proxy) = failed_proxy {
        sqlx::query("INSERT INTO web_search_proxy_cooldowns VALUES(?,CAST(unixepoch('subsec')*1000 AS INTEGER)+300000) ON CONFLICT(proxy_id) DO UPDATE SET until_ms=excluded.until_ms")
            .bind(proxy).execute(&mut *tx).await?;
    }
    tx.commit().await
}

pub(crate) async fn search(
    store: &Store,
    account: Option<&ForwardProxy>,
    query: &str,
    sender: &mut tokio::sync::oneshot::Sender<axum::response::Response>,
) -> Result<Completed, Failure> {
    let mut tx = store.0.begin().await.map_err(|_| Failure::Storage)?;
    let candidates = repo::candidates(store, &mut tx, account)
        .await
        .map_err(|_| Failure::Storage)?;
    tx.commit().await.map_err(|_| Failure::Storage)?;
    let mut ranked: Vec<_> = candidates
        .into_iter()
        .map(|p| {
            let score = if p.limit > 0 {
                p.remaining as f64 * (0.5 + random::<f64>())
            } else {
                0.0
            };
            (score, p)
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, p) in ranked {
        let slot = reserve(store, &p).await.map_err(|_| Failure::Storage)?;
        if matches!(slot, Reservation::Skip) {
            continue;
        }
        let result = tokio::select! {
            biased;
            _ = sender.closed() => None,
            r = provider::search(&p,query) => Some(r),
        };
        if let Some(Ok(hits)) = result {
            return Ok(Completed { hits, slot });
        }
        let network = matches!(result, Some(Err(provider::Failure::Network)));
        release(store, slot, p.proxy_id.as_deref().filter(|_| network))
            .await
            .map_err(|_| Failure::Storage)?;
        if result.is_none() {
            return Err(Failure::Cancelled);
        }
        if network && account.is_some() {
            return Err(Failure::AccountProxy);
        }
    }
    Err(Failure::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn month_end_quota_window_includes_the_upstream_buffer_day() {
        let sub = Utc.with_ymd_and_hms(2024, 1, 31, 11, 12, 13).unwrap();
        let now = Utc.with_ymd_and_hms(2024, 2, 5, 1, 0, 0).unwrap();
        assert_eq!(
            expiry(now, Some(sub.timestamp())),
            Utc.with_ymd_and_hms(2024, 3, 1, 0, 0, 0)
                .unwrap()
                .timestamp_millis()
        );
        assert_eq!(expiry(now, None) - now.timestamp_millis(), 32 * 86_400_000);
    }

    #[tokio::test]
    async fn only_one_search_uses_the_last_slot_and_reset_isolates_inflight_searches() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("search.db")).await.unwrap();
        let p = repo::Candidate {
            kind: "brave".into(),
            api_key: String::new(),
            proxy: None,
            proxy_id: None,
            limit: 1,
            remaining: 1,
            subscribed_at: None,
        };
        let (a, b) = tokio::join!(reserve(&store, &p), reserve(&store, &p));
        let first = match (a.unwrap(), b.unwrap()) {
            (taken @ Reservation::Limited(_), Reservation::Skip)
            | (Reservation::Skip, taken @ Reservation::Limited(_)) => taken,
            _ => panic!("expected exactly one reservation"),
        };
        sqlx::query("DELETE FROM web_search_quota WHERE kind='brave'")
            .execute(&store.0)
            .await
            .unwrap();
        let next = reserve(&store, &p).await.unwrap();
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
        Completed {
            slot: first,
            hits: Vec::new(),
        }
        .confirm(&mut tx)
        .await
        .unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT used FROM web_search_quota WHERE kind='brave'")
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
            0
        );
        tx.commit().await.unwrap();
        release(&store, next, None).await.unwrap();
        let done = Completed {
            hits: Vec::new(),
            slot: reserve(&store, &p).await.unwrap(),
        };
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
        done.confirm(&mut tx).await.unwrap();
        done.confirm(&mut tx).await.unwrap();
        tx.commit().await.unwrap();
        assert!(matches!(
            reserve(&store, &p).await.unwrap(),
            Reservation::Skip
        ));
    }
}
