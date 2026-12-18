//! Periodic refresh of already authorized accounts, sharing the manual repair path.
use super::*;
use futures_util::{StreamExt, stream};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{MissedTickBehavior, interval},
};

pub(super) fn in_cooldown(fields: &dto::PrivateFields, until: Option<i64>, now: i64) -> bool {
    until.is_some_and(|until| until > now)
        && fields
            .temp_unschedulable_reason
            .starts_with("token refresh retry exhausted:")
}

async fn candidates(store: &Store, cursor: &str) -> Result<Page> {
    let mut db = store.0.acquire().await?;
    let settings = &store.8.grok_refresh;
    let now = DateTime::<Utc>::from(SystemTime::now()).timestamp();
    page(
        store,
        &mut db,
        cursor,
        i64::from(settings.page_size),
        |id, fields, until| {
            if text(&fields.credentials, "refresh_token").is_empty()
                || in_cooldown(fields, until, now)
                || !due_with_window(id, &fields.credentials, now, settings.window_seconds)
            {
                return None;
            }
            Reason::classify(&fields.credentials, settings.window_seconds)
        },
    )
    .await
}

async fn cycle(store: &Store, cursor: &mut String, run: &watch::Sender<()>) -> Result<()> {
    let settings = &store.8.grok_refresh;
    let tripped = AtomicBool::new(false);
    let origin = repair::Origin::Background(&tripped);
    let mut failures = 0;
    let (mut refreshed, mut skipped, mut failed) = (0, 0, 0);
    loop {
        let page = tokio::select! {
            biased;
            _=run.closed()=>return Ok(()),
            result=candidates(store,cursor)=>result?,
        };
        let tasks = stream::iter(page.candidates)
            .map(|candidate| async move {
                let result = if origin.halted() || run.is_closed() {
                    Ok(repair::Outcome::Skipped)
                } else {
                    repair::apply(
                        store,
                        origin,
                        &candidate,
                        settings.window_seconds,
                        run.clone(),
                    )
                    .await
                };
                (candidate.id, result)
            })
            .buffer_unordered(settings.concurrency);
        tokio::pin!(tasks);
        let mut storage_failure = false;
        while let Some((id, result)) = tasks.next().await {
            use repair::Outcome::*;
            match result {
                Ok(Refreshed) => {
                    refreshed += 1;
                    failures = 0;
                    store.log_grok_token_rotation(&id, true);
                    continue;
                }
                Ok(Skipped) => {
                    skipped += 1;
                    continue;
                }
                Ok(Rejected | Blocked) => failures = 0,
                Ok(Failed) => failures += 1,
                Ok(ProviderFailure) => failures = settings.threshold,
                Err(_) => {
                    storage_failure = true;
                    failures = settings.threshold;
                }
            }
            failed += 1;
            store.log_grok_token_rotation(&id, false);
            if failures >= settings.threshold && !tripped.swap(true, Ordering::AcqRel) {
                store.log_warning(
                    "token_refresh.grok",
                    "Grok OAuth refresh suspended for this cycle",
                );
            }
        }
        if storage_failure {
            return Err(Error::Storage);
        }
        if run.is_closed() {
            return Ok(());
        }
        if let Some(next) = page.next
            && !tripped.load(Ordering::Acquire)
        {
            *cursor = next;
        } else {
            store.log_grok_refresh_counts(refreshed, skipped, failed);
            cursor.clear();
            return Ok(());
        }
    }
}

async fn schedule(store: Store, mut stop: watch::Receiver<()>) {
    let settings = &store.8.grok_refresh;
    if !settings.enabled {
        return;
    }
    let mut cursor = String::new();
    let mut ticks = interval(settings.check_interval);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {biased; _=stop.changed()=>return, _=ticks.tick()=>{}}
        // Closing this receiver stops unsent exchanges. A completed exchange may still need
        // to commit its replacement refresh token before the cycle or the process exits.
        let (run, active) = watch::channel(());
        let work = cycle(&store, &mut cursor, &run);
        tokio::pin!(work);
        let stopping = tokio::select! {
            biased;
            _=stop.changed()=>true,
            _=tokio::time::sleep(settings.cycle_timeout)=>false,
            result=&mut work=>{
                if result.is_err() {store.log_warning("token_refresh.grok","Grok OAuth account scan deferred");}
                continue;
            }
        };
        drop(active);
        if work.await.is_err() {
            store.log_warning("token_refresh.grok", "Grok OAuth account scan deferred");
        }
        if stopping {
            return;
        }
    }
}

impl Store {
    pub fn start_grok_token_refresh(&self) -> (watch::Sender<()>, JoinHandle<()>) {
        let (stop, stopped) = watch::channel(());
        (stop, tokio::spawn(schedule(self.clone(), stopped)))
    }
}
