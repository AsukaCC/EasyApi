use super::{
    Fault,
    config::Config,
    events::{self, Finding},
    guard,
    queue::{self, Job},
    repo,
    scanner::{self, Failure, Outcome, Verdict},
};
use crate::Store;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::watch,
    task::{JoinHandle, JoinSet},
};

impl Store {
    pub fn start_prompt_audit_worker(&self) -> (watch::Sender<()>, JoinHandle<()>) {
        let (stop, mut shutdown) = watch::channel(());
        let store = self.clone();
        let task = tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut cleanup = tokio::time::interval(Duration::from_secs(60));
            cleanup.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut tasks = JoinSet::new();
            let rt = &store.18.queue;
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown.changed() => break,
                    _ = cleanup.tick() => {
                        if queue::reclaim(&store).await.is_err() {
                            rt.worker.lock().unwrap_or_else(|e| e.into_inner()).error = "reclaim_failed";
                        }
                    }
                    Some(done) = tasks.join_next(), if !tasks.is_empty() => {
                        let mut stats = rt.worker.lock().unwrap_or_else(|e| e.into_inner());
                        stats.active = tasks.len();
                        match done {
                            Ok(Ok(())) => {
                                stats.processed += 1;
                                stats.last_processed = Some(events::timestamp());
                            }
                            Ok(Err(code)) => {
                                stats.failed += 1;
                                stats.error = code;
                            }
                            Err(_) => {
                                stats.failed += 1;
                                stats.error = "worker_panic";
                            }
                        }
                    }
                    _ = tick.tick() => (),
                    _ = rt.wake.notified() => (),
                }
                if dispatch(&store, &mut tasks).await.is_err() {
                    rt.worker.lock().unwrap_or_else(|e| e.into_inner()).error = "claim_job_failed";
                }
            }
            tasks.shutdown().await;
            rt.worker.lock().unwrap_or_else(|e| e.into_inner()).active = 0;
            rt.drain().await;
        });
        (stop, task)
    }
}
async fn dispatch(
    store: &Store,
    tasks: &mut JoinSet<Result<(), &'static str>>,
) -> Result<(), Fault> {
    let rt = &store.18.queue;
    let mut tx = store.0.begin().await?;
    let loaded = repo::load(&mut tx).await;
    let master = crate::settings::risk_control::enabled(&mut tx).await?;
    tx.commit().await?;
    let cfg = {
        let mut state = rt.worker.lock().unwrap_or_else(|e| e.into_inner());
        state.heartbeat = Some(events::timestamp());
        let cfg = match loaded {
            Ok(cfg) => Arc::new(cfg),
            Err(_) => {
                let Some(cfg) = state.config.clone() else {
                    return Ok(());
                };
                cfg
            }
        };
        if state.config_version != cfg.config_version || state.master != master {
            state.config_version = cfg.config_version;
            state.master = master;
            state.loaded_at = state.heartbeat.clone();
        }
        state.config = Some(cfg.clone());
        cfg
    };
    let limit = cfg.policy.worker_count.clamp(1, 32) as usize;
    if !master || !cfg.policy.enabled || tasks.len() >= limit || !queue::ready(store).await? {
        return Ok(());
    }
    while tasks.len() < limit {
        let Some(job) = queue::claim(store).await? else {
            break;
        };
        let store = store.clone();
        let cfg = cfg.clone();
        tasks.spawn(async move { process(&store, &cfg, &job).await });
        rt.worker.lock().unwrap_or_else(|e| e.into_inner()).active = tasks.len();
    }
    Ok(())
}

async fn process(store: &Store, cfg: &Config, job: &Job) -> Result<(), &'static str> {
    let bytes = job
        .payload(store)
        .await
        .map_err(|_| "payload_store_unavailable")?;
    let text = bytes
        .as_deref()
        .and_then(|bytes| std::str::from_utf8(bytes).ok());
    let Some(text) = text else {
        job.fail(store, "payload_missing", false)
            .await
            .map_err(|_| "job_update_failed")?;
        return Err("payload_missing");
    };
    let targets = guard::targets(store, cfg);
    if targets.is_empty() {
        job.fail(store, "no_enabled_endpoint", true)
            .await
            .map_err(|_| "job_update_failed")?;
        return Err("no_enabled_endpoint");
    }
    let started = Instant::now();
    let result = evaluate(store, cfg, job, text, &targets).await;
    store.18.metrics.observe(
        result.as_ref().map(|f| f.result.verdict).map_err(|e| *e),
        started.elapsed().as_millis() as u64,
    );
    match result {
        Ok(finding) => job
            .finish(store, text, finding, cfg.policy.store_pass_events)
            .await
            .map_err(|_| "result_record_failed"),
        Err(e) => {
            job.fail(store, e.code, e.retryable)
                .await
                .map_err(|_| "job_update_failed")?;
            Err(e.code)
        }
    }
}
async fn evaluate(
    store: &Store,
    cfg: &Config,
    job: &Job,
    text: &str,
    targets: &[guard::Target<'_>],
) -> Result<Finding, Failure> {
    let start = Instant::now();
    let limit = targets
        .iter()
        .map(|(ep, _)| ep.input_limit)
        .min()
        .filter(|n| (128..=100000).contains(n))
        .ok_or_else(Failure::invalid)?;
    let chunks: Vec<_> = guard::chunks(text, limit as usize).collect();
    let client = store.18.client()?;
    let mut outcome: Option<Outcome> = None;
    for chunk in &chunks {
        let mut last_error = Failure::unavailable(0, true);
        let mut part = None;
        for (i, (ep, token)) in targets.iter().enumerate() {
            if i > 0 {
                store
                    .18
                    .metrics
                    .failovers
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            // A long sequence of failed nodes can outlive one lease.
            if !job
                .renew(store)
                .await
                .map_err(|_| Failure::unavailable(0, true))?
            {
                return Err(Failure::unavailable(0, false));
            }
            match scanner::scan(client, ep, token, chunk, &cfg.policy.scanners).await {
                Ok(v) => {
                    part = Some(v);
                    break;
                }
                Err(e) if e.retryable => last_error = e,
                Err(e) => return Err(e),
            }
        }
        let next = part.ok_or(last_error)?;
        let block = next.verdict == Verdict::Block;
        if let Some(merged) = &mut outcome {
            merged.merge(next)
        } else {
            outcome = Some(next)
        }
        if block {
            break;
        }
    }
    Ok(Finding {
        result: outcome.ok_or_else(Failure::invalid)?,
        chunks: chunks.len(),
        latency_ms: start.elapsed().as_millis() as u64,
    })
}
