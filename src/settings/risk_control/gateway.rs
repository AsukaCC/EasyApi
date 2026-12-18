use super::{
    Fault,
    config::Config,
    logs::{self, CheckInput, Event},
    probe::{self, Input},
    repo,
    runtime::Job,
};
use crate::Store;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub(crate) async fn policy_for(store: &Store, group: Option<&str>, model: &str) -> Option<Config> {
    repo::runtime(store)
        .await
        .ok()
        .flatten()
        .filter(|cfg| cfg.in_scope(group, model))
}

pub(crate) async fn check(
    store: &Store,
    cfg: &Config,
    input: CheckInput<'_>,
    body: super::Body<'_>,
) -> Option<(u16, String)> {
    let p = &cfg.policy;
    let block = || (p.block_status as u16, p.block_message.clone());
    if cfg.keyword_in_scope(input.group, input.model) {
        if !p.blocked_keywords.is_empty()
            && let Some(hit) = cfg.keyword_hit(body.keyword_text())
        {
            store.17.decision("block", 0);
            store
                .17
                .enqueue(store, Job::Record(Event::keyword(&input, cfg, &hit)), p);
            return Some(block());
        }
        if p.keyword_blocking_mode == "keyword_only" {
            store.17.decision("allow", 0);
            return None;
        }
    }
    let (text, digest, media) = body.classifier();
    if text.is_empty() && media.is_none() {
        return None;
    }
    let hash = hex::encode(digest);
    let sync = p.mode == "pre_block";
    if p.pre_hash_check_enabled && repo::contains_hash(store, &hash).await.unwrap_or(false) {
        if sync {
            store.17.decision("block", 0);
        }
        let mut event = Event::new(&input, cfg, &text);
        event.rule("hash_block", "hash");
        store.17.enqueue(store, Job::Record(event), p);
        return Some((
            p.block_status as u16,
            format!("{}（hash: {}）", p.block_message, hash),
        ));
    }
    let sample = u16::from_be_bytes([digest[0], digest[1]]) % 100;
    if i64::from(sample) >= p.sample_rate {
        if sync {
            store.17.decision("allow", 0);
        }
        return None;
    }
    if cfg.profiles[&cfg.engine].keys.is_empty() {
        if sync {
            store.17.decision("error", 0);
        }
        return None;
    }
    let audit = Audit {
        event: Event::new(&input, cfg, &text),
        hash,
        model: input.model.into(),
        text,
        image: media.map(|m| m.url().into_owned()),
    };
    if !sync {
        store.17.enqueue(store, Job::Observe(audit), p);
        return None;
    }
    let _active = store.17.enter_preblock();
    let outcome = classify(store, cfg, audit, true).await;
    store.17.decision(outcome.action, outcome.latency);
    if let Some(mut event) = outcome.event {
        if outcome.action == "error" {
            event.queued = None;
            if logs::record_hit(store, event).await.is_err() {
                store.log_warning(
                    "content_moderation.record",
                    "Could not persist classifier error",
                );
            }
        } else {
            store.17.enqueue(store, Job::Record(event), p);
        }
    }
    (outcome.action == "block").then(block)
}

pub(super) struct Audit {
    event: Event,
    model: String,
    hash: String,
    text: String,
    image: Option<String>,
}
pub(super) async fn observe(store: &Store, mut audit: Audit) -> Result<bool, Fault> {
    let cfg = {
        let mut db = store.0.acquire().await?;
        repo::load(store, &mut db).await?
    };
    if !cfg.in_scope(audit.event.group.as_deref(), &audit.model)
        || cfg.profiles[&cfg.engine].keys.is_empty()
    {
        return Ok(false);
    }
    audit.event.refresh_policy(&cfg);
    audit.event.start();
    let outcome = classify(store, &cfg, audit, false).await;
    if let Some(event) = outcome.event {
        logs::record_hit(store, event).await?;
    }
    if outcome.action == "error" {
        return Err(Fault::Storage);
    }
    Ok(true)
}
struct Outcome {
    action: &'static str,
    latency: u64,
    event: Option<Event>,
}
async fn classify(store: &Store, cfg: &Config, audit: Audit, sync: bool) -> Outcome {
    let start = Instant::now();
    let input = Input {
        text: &audit.text,
        image: audit.image.as_deref(),
    };
    let result = attempts(store, cfg, &input, sync).await;
    let latency = start.elapsed().as_millis() as u64;
    let mut event = audit.event;
    let p = &cfg.policy;
    let mut flagged = false;
    let action = match result {
        Ok(v) => {
            flagged = v["flagged"] == true;
            if flagged || p.record_non_hits {
                event.classifier_result(&v);
                if flagged {
                    event.record_hash = Some(audit.hash);
                }
            }
            if sync && flagged { "block" } else { "allow" }
        }
        Err(message) => {
            if p.record_non_hits {
                let typesafe = cfg.engine == "typesafe";
                event.detail["error"] = json!(message);
                event.detail["engine_meta"] = json!({"engine":cfg.engine,"model":"","rules_version":if typesafe{"content-audit-13-zh-v1"}else{""},"skipped_images":usize::from(typesafe && input.image.is_some())});
            }
            "error"
        }
    };
    event.detail["action"] = json!(action);
    event.detail["flagged"] = json!(flagged);
    event.detail["upstream_latency_ms"] = json!(latency);
    if sync {
        event.queued = Some(Instant::now());
    }
    Outcome {
        action,
        latency,
        event: (flagged || p.record_non_hits).then_some(event),
    }
}
async fn attempts(
    store: &Store,
    cfg: &Config,
    input: &Input<'_>,
    sync: bool,
) -> Result<Value, String> {
    let engine = &cfg.engine;
    let profile = &cfg.profiles[engine];
    let health = &store.17.health;
    let mut error = "no moderation api key available".to_owned();
    for attempt in 0..=profile.retry_count {
        let i = health
            .next(engine, &profile.keys)
            .ok_or("no moderation api key available")?;
        let key = &profile.keys[i];
        let start = Instant::now();
        let call = sync.then(|| health.enter(engine, key));
        let (http, result) = probe::call(store, engine, profile, key, input).await;
        let elapsed = start.elapsed();
        if let Some(call) = call {
            call.finish(result.is_ok(), elapsed);
        }
        health.record(
            engine,
            key,
            http,
            result.as_ref().err().map(String::as_str),
            elapsed,
        );
        match result {
            Ok(v) => return Ok(v),
            Err(e) => error = e,
        }
        if http == 400 || attempt == profile.retry_count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100 * (attempt as u64 + 1))).await;
    }
    Err(error)
}
