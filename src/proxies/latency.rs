use super::{Error, Result, crypto, dto::Proxy, probe, quality, repo};
use crate::{Store, auth::Subject};
use futures_util::{StreamExt, stream};
use serde_json::Value;
use tokio::sync::Semaphore;

const PARALLELISM: usize = 16;
static SLOTS: Semaphore = Semaphore::const_new(PARALLELISM);

pub(super) fn schedule(store: Store, id: String, row: Proxy) {
    tokio::spawn(async move {
        let Ok(_slot) = SLOTS.acquire().await else {
            return;
        };
        observe(&store, &id, &row).await;
    });
}

// A large pasted batch queues UUIDs and keyed identities, never plaintext credentials.
// Dropping the sender on cancellation still drains the entries already committed.
pub(super) fn batch_queue(store: Store) -> tokio::sync::mpsc::UnboundedSender<(String, Vec<u8>)> {
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel::<(String, Vec<u8>)>();
    tokio::spawn(async move {
        stream::unfold(receiver, |mut receiver| async move {
            receiver.recv().await.map(|entry| (entry, receiver))
        })
        .for_each_concurrent(PARALLELISM, |(id, expected)| {
            queued(&store, id, Some(expected))
        })
        .await;
    });
    sender
}

pub(crate) struct ImportProbes {
    created: Vec<(String, Vec<u8>)>,
    reused: Option<Vec<String>>,
}

impl ImportProbes {
    pub(super) fn for_proxy_file() -> Self {
        Self {
            created: Vec::new(),
            reused: Some(Vec::new()),
        }
    }
    pub(crate) fn for_account_file() -> Self {
        Self {
            created: Vec::new(),
            reused: None,
        }
    }
    pub(super) fn created(&mut self, id: &str, endpoint: Vec<u8>) {
        self.created.push((id.to_owned(), endpoint));
    }
    pub(super) fn reused(&mut self, id: &str) {
        if let Some(ids) = &mut self.reused {
            ids.push(id.to_owned());
        }
    }

    pub(crate) async fn commit(
        self,
        tx: sqlx::Transaction<'static, sqlx::Sqlite>,
        store: &Store,
        after_commit: impl FnOnce(&Store) + Send + 'static,
    ) -> Result<()> {
        let reused = self.reused.unwrap_or_default();
        let store = store.clone();
        // Once COMMIT starts, a disconnected client cannot strand its accepted batch between
        // the SQLite commit and dispatch of the account and proxy follow-up tasks.
        tokio::spawn(async move {
            tx.commit().await?;
            after_commit(&store);
            if !self.created.is_empty() {
                let sender = batch_queue(store.clone());
                for item in self.created {
                    if sender.send(item).is_err() {
                        eprintln!("Could not schedule proxy latency observation");
                        break;
                    }
                }
            }
            if !reused.is_empty() {
                // The pinned proxy importer retests reused UUIDs in file order, including repetitions.
                tokio::spawn(async move {
                    for id in reused {
                        queued(&store, id, None).await;
                    }
                });
            }
            Ok(())
        })
        .await
        .map_err(|_| Error::Storage)?
    }
}

async fn queued(store: &Store, id: String, expected: Option<Vec<u8>>) {
    let Ok(_slot) = SLOTS.acquire().await else {
        return;
    };
    if matches!(
        observe_current(store, &id, expected.as_deref()).await,
        Err(Error::Storage)
    ) {
        eprintln!("Could not read endpoint for proxy latency observation");
    }
}

async fn observe_current(store: &Store, id: &str, expected: Option<&[u8]>) -> Result<()> {
    let row = {
        let mut db = store.0.acquire().await?;
        repo::load(&mut db, id).await?.into_edit_fields(&store.1)?.0
    };
    if expected.is_none_or(|tag| crypto::probe_endpoint(&store.1, &row) == tag) {
        observe(store, id, &row).await;
    }
    Ok(())
}

async fn observe(store: &Store, id: &str, row: &Proxy) {
    use crate::system_tests::{Outcome, ProxyTest};
    let ticket = ProxyTest::begin();
    let result = probe::measure(row).await;
    if ticket
        .finish(store, Outcome::from_success(result.ms.is_some()))
        .await
        .is_err()
    {
        store.log_warning("system.tests", "Could not persist proxy test");
    }
    if persist(store, id, row, result.observation(), &result.timezone, None)
        .await
        .is_err()
    {
        eprintln!("Could not persist proxy latency observation");
    }
}

pub(super) enum Check {
    Connection,
    Quality,
}

pub(super) async fn manual(store: &Store, who: &Subject, id: &str, check: Check) -> Result<Value> {
    let _slot = SLOTS.acquire().await.map_err(|_| Error::Storage)?;
    let row = {
        let mut tx = store.0.begin().await?;
        repo::authorize_write(&mut tx, who).await?;
        let row = repo::load(&mut tx, id).await?.into_edit_fields(&store.1)?.0;
        tx.commit().await?;
        row
    };
    let checked_at =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    use crate::system_tests::{Outcome, ProxyTest};
    let ticket = ProxyTest::begin();
    let result = probe::measure(&row).await;
    let (reply, observation) = match check {
        Check::Connection => (result.reply(), result.observation()),
        Check::Quality => {
            let report = quality::check(id, checked_at, &row, &result).await;
            (serde_json::json!(report), report.observation(&result))
        }
    };
    ticket
        .finish(store, Outcome::from_success(result.ms.is_some()))
        .await?;
    persist(store, id, &row, observation, &result.timezone, Some(who)).await?;
    Ok(reply)
}

async fn persist(
    store: &Store,
    id: &str,
    row: &Proxy,
    observation: Value,
    timezone: &str,
    who: Option<&Subject>,
) -> Result<()> {
    let Ok(mut tx) = store.0.begin_with("BEGIN IMMEDIATE").await else {
        // WAL readers can still check the session while another writer owns the database.
        if let Some(who) = who {
            let mut snapshot = store.0.begin().await?;
            repo::authorize_write(&mut snapshot, who).await?;
            snapshot.commit().await?;
        }
        eprintln!("Could not persist proxy latency observation");
        return Ok(());
    };
    if let Some(who) = who {
        repo::authorize_write(&mut tx, who).await?;
    }
    let (identity, _) = crypto::identity(&store.1, row);
    // The file-import identity normalizes whitespace. Check the actual dialed fields as well.
    let written = sqlx::query("INSERT INTO proxy_latency(proxy_id,observation,timezone)
        SELECT id,?,? FROM current_upstream_proxies WHERE id=? AND identity_tag=?
        AND host=? AND (auth_match_tag IS NULL OR auth_match_tag=?)
        ON CONFLICT(proxy_id) DO UPDATE SET observation=CASE
        WHEN json_type(excluded.observation,'$.quality_checked') IS NOT NULL THEN excluded.observation
        ELSE json_patch(
            json_remove(proxy_latency.observation,'$.latency_status','$.latency_message','$.latency_ms',
                '$.ip_address','$.country','$.country_code','$.region','$.city'),excluded.observation) END,
        timezone=CASE WHEN excluded.timezone='' THEN proxy_latency.timezone ELSE excluded.timezone END")
        .bind(observation.to_string()).bind(timezone).bind(id).bind(identity)
        .bind(&row.host).bind(crypto::auth_match(&store.1,&row.username,&row.password))
        .execute(&mut *tx).await;
    // Upstream returns the actual measurement even when its observation cache rejects an update.
    if written.is_err() || tx.commit().await.is_err() {
        eprintln!("Could not persist proxy latency observation");
    }
    Ok(())
}
