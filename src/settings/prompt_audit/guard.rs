use super::{
    config::{Config, Endpoint},
    probe::Probe,
    scanner::{self, Failure, Outcome, Verdict},
    transcript,
};
use crate::{Store, settings::risk_control::Body};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::Semaphore;

pub(crate) struct Runtime {
    pub(super) probes: Mutex<HashMap<String, Probe>>,
    pub(super) metrics: super::metrics::Metrics,
    pub(super) queue: super::queue::Runtime,
    global: Semaphore,
    nodes: Mutex<HashMap<String, Weak<Semaphore>>>,
    client: OnceLock<reqwest::Client>,
    expected_blocking: AtomicBool,
}
impl Default for Runtime {
    fn default() -> Self {
        Self {
            probes: Default::default(),
            metrics: Default::default(),
            queue: Default::default(),
            global: Semaphore::new(64),
            nodes: Default::default(),
            client: Default::default(),
            expected_blocking: Default::default(),
        }
    }
}
impl Runtime {
    pub(super) fn mode_changed(&self, blocking: bool) {
        self.expected_blocking.store(blocking, Ordering::Release);
    }
    fn node(&self, id: &str) -> Arc<Semaphore> {
        let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(node) = nodes.get(id).and_then(Weak::upgrade) {
            return node;
        }
        nodes.retain(|_, node| node.strong_count() > 0);
        let node = Arc::new(Semaphore::new(16));
        nodes.insert(id.into(), Arc::downgrade(&node));
        node
    }
    pub(super) fn client(&self) -> Result<&reqwest::Client, Failure> {
        if self.client.get().is_none() {
            let client = reqwest::Client::builder()
                .no_proxy()
                .connect_timeout(Duration::from_secs(3))
                .build()
                .map_err(|_| Failure::unavailable(0, false))?;
            let _ = self.client.set(client);
        }
        Ok(self.client.get().expect("HTTP transport installed"))
    }
}

pub(crate) struct ActivePolicy(Arc<Config>);
pub(crate) async fn policy_for(
    store: &Store,
    group: Option<&str>,
) -> Result<Option<ActivePolicy>, &'static str> {
    let runtime = &store.18;
    let raw: Option<String> = match super::repo::active_config(store).await {
        Ok(raw) => raw,
        Err(_) => {
            return if runtime.expected_blocking.load(Ordering::Acquire) {
                Err("prompt_guard_unavailable")
            } else {
                Ok(None)
            };
        }
    };
    let Some(raw) = raw else {
        runtime.mode_changed(false);
        return Ok(None);
    };
    let cfg = match serde_json::from_str::<Config>(&raw) {
        Ok(cfg) => {
            runtime.mode_changed(cfg.policy.blocking_enabled);
            Arc::new(cfg)
        }
        Err(_) => {
            if let Ok(intent) = serde_json::from_str::<super::repo::Intent>(&raw) {
                runtime.mode_changed(intent.enabled && intent.blocking_enabled);
            }
            let previous = runtime
                .queue
                .worker
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .config
                .clone();
            if runtime.expected_blocking.load(Ordering::Acquire)
                && !previous
                    .as_ref()
                    .is_some_and(|c| c.policy.enabled && c.policy.blocking_enabled)
            {
                return Err("prompt_guard_unavailable");
            }
            let Some(cfg) = previous.filter(|c| c.policy.enabled) else {
                return Ok(None);
            };
            cfg
        }
    };
    if !cfg.policy.all_groups
        && !group.is_some_and(|id| cfg.policy.group_ids.iter().any(|g| g == id))
    {
        return Ok(None);
    }
    Ok(Some(ActivePolicy(cfg)))
}
pub(crate) async fn audit(
    store: &Store,
    policy: &ActivePolicy,
    input: crate::settings::risk_control::CheckInput<'_>,
    body: Body<'_>,
    stage: &str,
) -> Option<&'static str> {
    let runtime = &store.18;
    let cfg = &policy.0;
    let protocol = match body {
        Body::Gemini(_) => "gemini",
        Body::Messages(_) => "anthropic_messages",
        Body::AlphaSearch(_) => "openai_alpha_search",
        Body::SystemOne(_) => "typesafe_systemone",
        Body::Embeddings(_) => "openai_embeddings",
        Body::Chat(_) => "openai_chat_completions",
        Body::Images(_) => "openai_images",
        Body::Responses(_) => "openai_responses",
    };
    if !cfg.policy.blocking_enabled {
        super::queue::enqueue(store, cfg, input, body, protocol, stage);
        return None;
    }
    let (regions, message_count) = transcript::regions(body, cfg.policy.blocking_latest_turn_only);
    if regions.is_empty() {
        return None;
    }
    let start = std::time::Instant::now();
    let failed = |e: Failure| {
        runtime
            .metrics
            .observe(Err(e), start.elapsed().as_millis() as u64);
        Some(e.code)
    };
    let targets = targets(store, cfg);
    let Some((first, _)) = targets.first() else {
        return failed(Failure::unavailable(0, false));
    };
    let limit = targets
        .iter()
        .map(|(ep, _)| ep.input_limit)
        .min()
        .unwrap_or(4000);
    if !(128..=100000).contains(&limit) || !(100..=30000).contains(&first.timeout_ms) {
        return failed(Failure::unavailable(0, false));
    }
    let Ok(_permit) = runtime.global.try_acquire() else {
        runtime
            .metrics
            .bulkhead_full
            .fetch_add(1, Ordering::Relaxed);
        return failed(Failure::unavailable(0, false));
    };
    let Ok(client) = runtime.client() else {
        return failed(Failure::unavailable(0, false));
    };
    let chunks: Vec<_> = regions
        .iter()
        .flat_map(|s| chunks(s, limit as usize))
        .collect();
    if chunks.is_empty() {
        runtime
            .metrics
            .observe(Ok(Verdict::Pass), start.elapsed().as_millis() as u64);
        return None;
    }
    let decision = async {
        let mut aggregate: Option<Outcome> = None;
        for chunk in &chunks {
            let part = scan_chunk(runtime, client, &targets, chunk, &cfg.policy.scanners).await?;
            let blocked = part.verdict == Verdict::Block;
            if let Some(result) = &mut aggregate {
                result.merge(part)
            } else {
                aggregate = Some(part)
            }
            if blocked {
                break;
            }
        }
        aggregate.ok_or_else(Failure::invalid)
    };
    let result =
        tokio::time::timeout(Duration::from_millis(first.timeout_ms as u64), decision).await;
    match result {
        Ok(Ok(outcome)) => {
            runtime
                .metrics
                .observe(Ok(outcome.verdict), start.elapsed().as_millis() as u64);
            let blocked = outcome.verdict == Verdict::Block;
            let finding = super::events::Finding {
                result: outcome,
                chunks: chunks.len(),
                latency_ms: start.elapsed().as_millis() as u64,
            };
            let snapshot = super::events::snapshot(input, protocol, stage, message_count);
            if super::events::record(store, cfg, snapshot, &regions.join("\n\n"), finding)
                .await
                .is_err()
            {
                runtime
                    .metrics
                    .record_failed
                    .fetch_add(1, Ordering::Relaxed);
                eprintln!("prompt_audit: result_record_failed");
            }
            blocked.then_some("prompt_guard_blocked")
        }
        Ok(Err(e)) => failed(e),
        Err(_) => failed(Failure {
            timeout: true,
            ..Failure::unavailable(0, true)
        }),
    }
}

pub(super) type Target<'a> = (&'a Endpoint, zeroize::Zeroizing<String>);
pub(super) fn targets<'a>(store: &Store, cfg: &'a Config) -> Vec<Target<'a>> {
    cfg.endpoints
        .iter()
        .filter(|ep| ep.fields.enabled)
        .filter_map(|ep| Some((&ep.fields, ep.token(store).ok()?)))
        .collect()
}
pub(super) fn chunks(text: &str, limit: usize) -> impl Iterator<Item = &str> {
    text.split(transcript::PRIORITY)
        .flat_map(move |mut region| {
            std::iter::from_fn(move || {
                if region.is_empty() {
                    return None;
                }
                let end = region
                    .char_indices()
                    .nth(limit)
                    .map_or(region.len(), |(i, _)| i);
                let (chunk, rest) = region.split_at(end);
                region = rest;
                Some(chunk)
            })
        })
}
async fn scan_chunk(
    runtime: &Runtime,
    client: &reqwest::Client,
    targets: &[(&Endpoint, zeroize::Zeroizing<String>)],
    text: &str,
    scanners: &[String],
) -> Result<Outcome, Failure> {
    let mut last = Failure::unavailable(0, true);
    for (i, (ep, token)) in targets.iter().enumerate() {
        if i > 0 {
            runtime.metrics.failovers.fetch_add(1, Ordering::Relaxed);
        }
        let node = runtime.node(&ep.id);
        let Ok(_permit) = node.try_acquire() else {
            runtime
                .metrics
                .bulkhead_full
                .fetch_add(1, Ordering::Relaxed);
            last = Failure::unavailable(0, true);
            continue;
        };
        match scanner::scan(client, ep, token, text, scanners).await {
            Err(e) if e.retryable => last = e,
            result => return result,
        }
    }
    Err(last)
}
