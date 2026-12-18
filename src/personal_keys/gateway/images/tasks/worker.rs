use super::super::capacity;
use super::*;
use axum::body::Body;
use std::sync::Weak;
use zeroize::Zeroizing;

pub(in crate::personal_keys::gateway) fn start(g: &Arc<Gateway>) {
    for index in 0..g.store.8.image_task_queue.workers() {
        tokio::spawn(run(Arc::downgrade(g), g.image_tasks.clone(), index == 0));
    }
}

async fn run(weak: Weak<Gateway>, queue: Arc<Queue>, cleanup: bool) {
    let mut last_cleanup = None;
    while let Some(g) = weak.upgrade() {
        if cleanup && last_cleanup.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(60)) {
            last_cleanup = Some(Instant::now());
            if expire(&g).await.is_err() {
                g.store
                    .log_warning("gateway.images", "Expired image tasks could not be cleaned");
            }
        }
        match claim(&g).await {
            Ok(Some(task)) => {
                if work(&g, &task).await.is_err() {
                    g.store
                        .log_warning("gateway.images", "Image task lease could not be finalized");
                }
                continue;
            }
            Ok(None) => (),
            Err(_) => g
                .store
                .log_warning("gateway.images", "Image task queue read failed"),
        }
        drop(g);
        tokio::select! {()=queue.wake.notified()=>(),()=tokio::time::sleep(Duration::from_secs(3))=>()}
    }
}
async fn expire(g: &Gateway) -> Result<()> {
    let stale:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_grok_video_cache WHERE expires_ms<=CAST(unixepoch('subsec')*1000 AS INTEGER))")
        .fetch_one(&g.store.0).await?;
    if stale {
        sqlx::query("DELETE FROM legacy_grok_video_cache WHERE tag IN (SELECT tag FROM legacy_grok_video_cache WHERE expires_ms<=CAST(unixepoch('subsec')*1000 AS INTEGER) ORDER BY expires_ms LIMIT 128)")
            .execute(&g.store.0).await?;
    }
    let any: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM image_tasks WHERE retention_ms<=CAST(unixepoch('subsec')*1000 AS INTEGER))",
    )
    .fetch_one(&g.store.0)
    .await?;
    if any {
        let keys:Vec<String>=sqlx::query_scalar("DELETE FROM image_tasks WHERE id IN (SELECT id FROM image_tasks WHERE retention_ms<=CAST(unixepoch('subsec')*1000 AS INTEGER) ORDER BY retention_ms LIMIT 64) RETURNING payload_key").fetch_all(&g.store.0).await?;
        let storage = Artifacts::current(&g.store).await.ok().flatten();
        for key in keys {
            remove_body(g, storage.as_ref(), &key).await;
        }
    }
    Ok(())
}
async fn claim(g: &Gateway) -> Result<Option<Task>> {
    let id:Option<String>=sqlx::query_scalar("SELECT id FROM image_tasks WHERE status IN ('queued','processing') AND due<=unixepoch() AND retention_ms>CAST(unixepoch('subsec')*1000 AS INTEGER) ORDER BY due,created_at LIMIT 1")
        .fetch_optional(&g.store.0).await?;
    let Some(id) = id else {
        return Ok(None);
    };
    let lease = uuid::Uuid::new_v4().to_string();
    Ok(sqlx::query_as("UPDATE image_tasks SET status='processing',attempt=attempt+1,lease=?,due=unixepoch()+?+1 WHERE id=? AND status IN ('queued','processing') AND due<=unixepoch() AND retention_ms>CAST(unixepoch('subsec')*1000 AS INTEGER) RETURNING *")
        .bind(lease).bind(g.store.8.image_task_queue.idle()).bind(id).fetch_optional(&g.store.0).await?)
}
struct Outcome {
    code: u16,
    doc: Value,
    retry: bool,
}
impl Outcome {
    fn error(code: u16, kind: &str, message: &str) -> Self {
        Self {
            code,
            doc: json!({"type":kind,"message":message}),
            retry: false,
        }
    }
}
async fn work(g: &Gateway, task: &Task) -> Result<()> {
    let idle = g.store.8.image_task_queue.idle();
    let lease = task.lease.as_deref().ok_or_else(offline)?;
    let execution = tokio::time::timeout(Duration::from_secs(1800), execute(g, task));
    tokio::pin!(execution);
    let mut timer = tokio::time::interval(Duration::from_millis(
        (i64::from(idle) * 250).clamp(100, 2000) as u64,
    ));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut renewed = Instant::now();
    let out = loop {
        tokio::select! {
            result=&mut execution=> break match result{
                Ok(Ok(out))=>out,
                Ok(Err(e))=>Outcome::error(e.0,e.1,&e.2),
                Err(_)=>Outcome::error(504,"timeout_error","image generation task timed out"),
            },
            _=timer.tick()=>{
                let live=if renewed.elapsed()>=Duration::from_millis(i64::from(idle) as u64*300){
                    renewed=Instant::now();
                    sqlx::query("UPDATE image_tasks SET due=unixepoch()+?+1 WHERE id=? AND lease=?")
                        .bind(idle).bind(&task.id).bind(lease).execute(&g.store.0).await?.rows_affected()==1
                }else{
                    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM image_tasks WHERE id=? AND lease=?)")
                        .bind(&task.id).bind(lease).fetch_one(&g.store.0).await?
                };
                if !live{return Ok(());}
            }
        }
    };
    if out.retry && !task.detached && task.attempt < g.store.8.image_task_queue.attempts() {
        let delay = i64::from(task.attempt).pow(2).saturating_mul(5);
        sqlx::query("UPDATE image_tasks SET status='queued',due=unixepoch()+?,lease=NULL WHERE id=? AND lease=?")
            .bind(delay).bind(&task.id).bind(lease).execute(&g.store.0).await?;
        return Ok(());
    }
    let success = (200..300).contains(&out.code);
    let blob = task.seal_result(g, &out.doc)?;
    let updated=sqlx::query("UPDATE image_tasks SET status=?,http_status=?,response=?,completed_at=unixepoch(),legacy_expiry_ms=NULL,expires_at=unixepoch()+86400,lease=NULL WHERE id=? AND lease=?")
        .bind(if success{"completed"}else{"failed"}).bind(out.code).bind(blob).bind(&task.id).bind(lease)
        .execute(&g.store.0).await?.rows_affected();
    if success && updated == 1 {
        let storage = Artifacts::current(&g.store).await.ok().flatten();
        remove_body(g, storage.as_ref(), &task.payload_key).await;
    }
    Ok(())
}
async fn execute(g: &Gateway, task: &Task) -> Result<Outcome> {
    let blob: Vec<u8> = sqlx::query_scalar(
        "SELECT envelope FROM personal_keys WHERE id=? AND user_id=? AND deleted_at IS NULL",
    )
    .bind(&task.key_id)
    .bind(&task.user_id)
    .fetch_optional(&g.store.0)
    .await?
    .ok_or_else(|| {
        Error::new(
            401,
            "authentication_error",
            "API key is no longer available",
        )
    })?;
    let key = Zeroizing::new(
        crypto::unwrap(&g.store.1, &task.user_id, &task.key_id, &blob).map_err(|_| offline())?,
    );
    let mut bearer =
        HeaderValue::from_str(&format!("Bearer {}", key.as_str())).map_err(|_| offline())?;
    bearer.set_sensitive(true);
    let peer = task
        .peer
        .as_deref()
        .map(str::parse::<IpAddr>)
        .transpose()
        .map_err(|_| offline())?;
    let artifacts = Artifacts::current(&g.store).await.map_err(|_| offline())?;
    if !task.detached && artifacts.is_none() {
        return Err(Error::new(
            503,
            "api_error",
            "image task object storage is unavailable",
        ));
    }
    let bytes = task
        .body(g, artifacts.as_ref())
        .await
        .map_err(|_| Error::new(502, "api_error", "failed to read image task request"))?;
    drop(artifacts);
    let request = Request::post(format!("/v1/images/{}", task.endpoint))
        .header(header::AUTHORIZATION, bearer)
        .header(header::CONTENT_TYPE, &task.content_type)
        .header(
            "idempotency-key",
            format!("{}/{}", task.id, task.generation),
        )
        .extension(SubmittedPlatform(task.platform.clone()))
        .extension(crate::settings::ops::system_logs::access::Peer(peer))
        .body(Body::from(bytes))
        .map_err(|_| offline())?;
    let response = super::super::ingress(State(g.clone()), request).await;
    let code = response.status();
    let data = to_bytes(response.into_body(), g.store.8.response_read_limit())
        .await
        .map_err(|_| upstream_error())?;
    if !code.is_success() {
        let mut doc: Value = serde_json::from_slice(&data)
            .unwrap_or_else(|_| json!({"type":"api_error","message":"image generation failed"}));
        let retry = code.is_server_error() && !(task.platform == "openai" && capacity(&doc));
        if doc.get("error").is_some() {
            doc = doc["error"].take();
        }
        return Ok(Outcome {
            code: code.as_u16(),
            doc,
            retry,
        });
    }
    let result = serde_json::from_slice(&data).map_err(|_| {
        Error::new(
            502,
            "api_error",
            "upstream returned an invalid image response",
        )
    })?;
    // A canceled execution can overlap a manual retry during object upload.
    // Give each lease its own result objects so a late write cannot replace them.
    let object_id = format!("{}-{}", task.id, task.lease.as_deref().ok_or_else(offline)?);
    // Resolve again at completion: an administrator may change or disable the uploader during generation.
    let result =
        if let Some(uploader) = Artifacts::current(&g.store).await.map_err(|_| offline())? {
            uploader.rewrite(&object_id, result).await.map_err(|_| {
                Error::new(
                    502,
                    "api_error",
                    "failed to store generated image to object storage",
                )
            })?
        } else {
            result
        };
    Ok(Outcome {
        code: code.as_u16(),
        doc: result,
        retry: false,
    })
}
