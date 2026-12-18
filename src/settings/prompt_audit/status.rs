use super::{Fault, repo};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    extract::State,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::sync::atomic::Ordering;

pub(super) async fn read(
    State(store): State<Store>,
    actor: AdminCredential,
) -> Result<Response, Fault> {
    let mut tx = store.0.begin().await?;
    if let Err(e) = actor.actor_on(&mut tx, ScopedPermission::FullAccess).await {
        return Ok(e.into_response());
    }
    let cfg = repo::load(&mut tx).await;
    let intent = if cfg.is_err() {
        Some(repo::intent(&mut tx).await?)
    } else {
        None
    };
    let master = crate::settings::risk_control::enabled(&mut tx).await?;
    let queue = repo::queue_stats(&mut tx).await;
    let payload = repo::payload_available(&mut tx).await;
    tx.commit().await?;
    let rt = &store.18;
    let worker = rt
        .queue
        .worker
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let cfg = cfg.as_ref().ok().or(worker.config.as_deref());
    let expected = intent
        .as_ref()
        .map(|i| i.config_version)
        .or_else(|| cfg.map(|c| c.config_version))
        .unwrap_or(1)
        .max(1);
    let mode = if master
        && intent
            .as_ref()
            .is_some_and(|i| i.enabled && i.blocking_enabled)
    {
        "blocking"
    } else {
        cfg.map_or("off", |c| c.policy.mode(master))
    };

    let alive = worker
        .heartbeat
        .as_ref()
        .and_then(|time| chrono::DateTime::parse_from_rfc3339(time).ok())
        .is_some_and(|heartbeat| {
            let now: chrono::DateTime<chrono::Utc> = std::time::SystemTime::now().into();
            now.signed_duration_since(heartbeat) <= chrono::Duration::seconds(10)
        });
    let db_ok = queue.is_ok();
    let status = if mode == "off" {
        "disabled"
    } else if alive
        && intent.is_none()
        && worker.config_version == expected
        && master == worker.master
        && db_ok
        && payload
    {
        "running"
    } else {
        "degraded"
    };
    let endpoints = rt.probes.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut data = json!({"process_status":status,"effective_mode":mode,"expected_config_version":expected,
        "active_config_version":worker.config_version,"worker_total":cfg.map_or(0,|c|c.policy.worker_count),"worker_active":worker.active,
        "queue_capacity":cfg.map_or(0,|c|c.policy.queue_capacity),"queue":queue.unwrap_or_else(|_|json!({"staging":0,"queued":0,"processing":0,"retry":0,"done":0,"failed":0,"active":0})),
        "processed_total":worker.processed,"failed_total":worker.failed,"enqueued_total":rt.queue.enqueued.load(Ordering::Relaxed),
        "dropped_total":rt.queue.dropped.load(Ordering::Relaxed),"database_status":if db_ok{"ok"}else{"error"},
        "redis_status":if payload{"ok"}else{"error"},"endpoints":endpoints,"guard_metrics":rt.metrics.snapshot()});
    for (key, value) in [
        ("config_loaded_at", worker.loaded_at),
        ("worker_heartbeat_at", worker.heartbeat),
        ("last_processed_at", worker.last_processed),
    ] {
        if let Some(value) = value {
            data[key] = json!(value);
        }
    }
    if intent.is_some() {
        data["config_load_error"] = json!("Prompt Audit configuration could not be loaded");
    }
    let code = if !worker.error.is_empty() {
        worker.error
    } else if !db_ok {
        "database_unavailable"
    } else if !payload {
        "payload_store_unavailable"
    } else {
        ""
    };
    if !code.is_empty() {
        data["last_error_code"] = json!(code);
        data["last_error_message"] = json!(match code {
            "prompt_guard_unavailable" | "payload_store_unavailable" | "payload_missing" =>
                "Prompt Audit dependency is unavailable",
            "prompt_guard_invalid_response" => "Prompt Guard returned an invalid response",
            "worker_panic" => "Prompt Audit worker failed",
            _ => "Prompt Audit operation failed",
        });
    }
    Ok(proxies::success(data))
}
