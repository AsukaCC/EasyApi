use super::{
    Action, CURRENT, cache, eligible, github, package,
    restart::{Request, retry, unavailable},
    switch,
};
use crate::{Store, auth::scoped::AdminCredential, proxies};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::TempDir;

fn error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({"code":status.as_u16(),"message":message})),
    )
        .into_response()
}
fn failure(message: &str) -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, message)
}
fn success(data: Value, replayed: bool) -> Response {
    let mut result = crate::settings::ok(data).into_response();
    if replayed {
        result
            .headers_mut()
            .insert("x-idempotency-replayed", "true".parse().unwrap());
    }
    result
}

pub(super) async fn update(
    State(store): State<Store>,
    who: AdminCredential,
    exe: Option<Extension<PathBuf>>,
    Extension(lock): Extension<super::RefreshLock>,
    headers: HeaderMap,
) -> Response {
    dispatch(store, who, headers, exe, lock, Action::Update).await
}

async fn dispatch(
    store: Store,
    who: AdminCredential,
    headers: HeaderMap,
    exe: Option<Extension<PathBuf>>,
    lock: super::RefreshLock,
    action: Action,
) -> Response {
    let task = tokio::spawn(async move {
        let path = exe.as_ref().map(|e| e.0.as_path());
        execute(&store, &who, &headers, path, &lock, action)
            .await
            .unwrap_or_else(|r| r)
    });
    task.await.unwrap_or_else(|_| unavailable())
}

enum Plan {
    Current(String),
    Local,
    Download(github::ReleaseInfo),
}

async fn prepare(
    store: &Store,
    action: &Action,
    op: &str,
    exe: Option<&Path>,
    lock: &super::RefreshLock,
) -> Result<(Value, Option<TempDir>), Response> {
    let plan = match action {
        Action::Update => {
            let info = super::lookup(store, lock, true).await;
            if info.has_update {
                Plan::Download(
                    info.release_info
                        .ok_or_else(|| failure("missing release metadata"))?,
                )
            } else {
                Plan::Current(info.latest_version)
            }
        }
        Action::Rollback(v) if v.is_empty() => Plan::Local,
        Action::Rollback(v) => {
            let rows = github::recent(store).await.map_err(|e| failure(&e))?;
            let target = v.strip_prefix('v').unwrap_or(v);
            let found = eligible(rows, CURRENT)
                .into_iter()
                .find(|r| r.tag_name.strip_prefix('v').unwrap_or(&r.tag_name) == target)
                .ok_or_else(|| {
                    proxies::Error::ProxyFailure(
                        StatusCode::BAD_REQUEST,
                        "ROLLBACK_VERSION_NOT_ALLOWED",
                        "version is not in the allowed rollback list",
                    )
                    .into_response()
                })?;
            Plan::Download(found.info)
        }
        Action::Restart => unreachable!(),
    };
    if let Plan::Current(latest) = plan {
        return Ok((
            json!({"operation_id":op,"message":"Already up to date","already_up_to_date":true,"current_version":CURRENT,"latest_version":latest}),
            None,
        ));
    }
    let exe = exe.ok_or_else(|| failure("missing executable path"))?;
    let parent = exe
        .parent()
        .ok_or_else(|| failure("missing executable directory"))?;
    let dir = tempfile::Builder::new()
        .prefix(".easyapi-install-")
        .tempdir_in(parent)
        .map_err(|_| failure("cannot create installation directory"))?;
    match plan {
        Plan::Local => {
            let backup = switch::backup(exe);
            if !std::fs::symlink_metadata(&backup).is_ok_and(|m| m.is_file()) {
                return Err(failure("no backup found"));
            }
            std::fs::hard_link(backup, dir.path().join("next"))
                .map_err(|_| failure("cannot stage backup"))?;
        }
        Plan::Download(info) => package::stage(store, &info, dir.path())
            .await
            .map_err(|e| failure(&e.to_string()))?,
        _ => unreachable!(),
    }
    let mut value = json!({"message":"Update completed. Please restart the service.","operation_id":op,"need_restart":true});
    if let Action::Rollback(v) = action {
        value["version"] = v.clone().into();
        value["message"] = "Rollback completed. Please restart the service.".into();
    }
    Ok((value, Some(dir)))
}

async fn record(
    db: &mut SqliteConnection,
    request: &Request,
    status: &str,
    lock: Option<i64>,
    expires: i64,
    blob: Option<&[u8]>,
) -> Result<(), Response> {
    sqlx::query("INSERT INTO system_install_receipts(scope,key_hash,fingerprint,status,locked_us,expires_us,envelope)
        VALUES(?,?,?,?,?,?,?) ON CONFLICT(scope,key_hash) DO UPDATE SET fingerprint=excluded.fingerprint,status=excluded.status,
        locked_us=excluded.locked_us,expires_us=excluded.expires_us,envelope=excluded.envelope")
        .bind(&request.scope).bind(&request.key_hash).bind(&request.fingerprint).bind(status).bind(lock).bind(expires).bind(blob)
        .execute(db).await.map_err(|_|unavailable())?;
    Ok(())
}

fn after(now: i64, seconds: i64) -> i64 {
    now.saturating_add(seconds.saturating_mul(1_000_000))
}

async fn execute(
    store: &Store,
    who: &AdminCredential,
    headers: &HeaderMap,
    exe: Option<&Path>,
    lock: &super::RefreshLock,
    action: Action,
) -> Result<Response, Response> {
    let key = proxies::create_key(headers).map_err(IntoResponse::into_response)?;
    let config = store.8.idempotency;
    if key.is_empty() && !config.observe_only {
        return Err(proxies::Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "IDEMPOTENCY_KEY_REQUIRED",
            "idempotency key is required",
        )
        .into_response());
    }
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| unavailable())?;
    let mut request = Request::new(&mut tx, who, key, &action).await?;
    let pending: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM system_install_switch)")
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| unavailable())?;
    if pending {
        tx.rollback().await.map_err(|_| unavailable())?;
        store
            .recover_system_install(exe.ok_or_else(unavailable)?)
            .await
            .map_err(|_| unavailable())?;
        tx = store
            .0
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|_| unavailable())?;
        request = Request::new(&mut tx, who, key, &action).await?;
    }
    let now = cache::now_us();
    let op = action.scope().trim_start_matches("admin.system.");
    let missing:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_usage_manifest h WHERE NOT EXISTS
        (SELECT 1 FROM legacy_system_install_manifest r WHERE r.source_id=h.source_id AND r.operation=?)) OR EXISTS(SELECT 1 FROM system_install_switch)")
        .bind(op).fetch_one(&mut *tx).await.map_err(|_|unavailable())?;
    if missing {
        return Err(unavailable());
    }
    if !key.is_empty()
        && let Some(data) = request.replay(store, &mut tx, now, &action).await?
    {
        return Ok(success(data, true));
    }
    sqlx::query("DELETE FROM system_install_receipts WHERE expires_us<=?")
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|_| unavailable())?;
    let busy: Option<(String, i64)> = sqlx::query_as(
        "SELECT lock_owner,locked_us FROM system_operation_state WHERE singleton=1 AND locked_us>?",
    )
    .bind(now)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| unavailable())?;
    let ttl = after(now, config.system_operation_ttl_seconds);
    if let Some((owner, end)) = busy {
        if !key.is_empty() {
            record(
                &mut tx,
                &request,
                "failed_retryable",
                Some(after(now, config.failed_retry_backoff_seconds)),
                ttl,
                None,
            )
            .await?;
        }
        tx.commit().await.map_err(|_| unavailable())?;
        return Err(retry(
            "SYSTEM_OPERATION_BUSY",
            "another system operation is in progress",
            ((end - now) / 1_000_000).max(1),
            (!owner.is_empty()).then_some(owner.as_str()),
        ));
    }
    let mut lease = after(now, config.processing_timeout_seconds);
    sqlx::query("UPDATE system_operation_state SET lock_owner=?,locked_us=? WHERE singleton=1")
        .bind(&request.op)
        .bind(lease)
        .execute(&mut *tx)
        .await
        .map_err(|_| unavailable())?;
    if !key.is_empty() {
        record(
            &mut tx,
            &request,
            "processing",
            Some(lease),
            ttl.max(lease),
            None,
        )
        .await?;
    }
    tx.commit().await.map_err(|_| unavailable())?;

    let preparation = tokio::time::timeout(
        Duration::from_secs(15 * 60),
        prepare(store, &action, &request.op, exe, lock),
    );
    tokio::pin!(preparation);
    // Fence renewals and the eventual switch with the last lease we actually acquired.
    let heartbeat =
        Duration::from_secs((config.processing_timeout_seconds / 3).clamp(1, 300) as u64);
    let prepared = loop {
        tokio::select! {
            result=&mut preparation=>break result.unwrap_or_else(|_|Err(failure("system installation timed out"))),
            _=tokio::time::sleep(heartbeat)=>{
                let now=cache::now_us();
                let next=after(now,config.processing_timeout_seconds);
                let mut tx=store.0.begin_with("BEGIN IMMEDIATE").await.map_err(|_|unavailable())?;
                let renewed=sqlx::query("UPDATE system_operation_state SET locked_us=? WHERE singleton=1 AND lock_owner=? AND locked_us=?")
                    .bind(next).bind(&request.op).bind(lease).execute(&mut *tx).await.map_err(|_|unavailable())?;
                if renewed.rows_affected()!=1 {return Err(unavailable());}
                if !key.is_empty() {
                    record(&mut tx,&request,"processing",Some(next),after(now,config.system_operation_ttl_seconds).max(next),None).await?;
                }
                tx.commit().await.map_err(|_|unavailable())?;
                lease=next;
            }
        }
    };
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| unavailable())?;
    let cleared=sqlx::query("UPDATE system_operation_state SET lock_owner=NULL,locked_us=NULL WHERE singleton=1 AND lock_owner=? AND locked_us=?")
        .bind(&request.op).bind(lease).execute(&mut *tx).await.map_err(|_|unavailable())?;
    if cleared.rows_affected() != 1 {
        return Err(unavailable());
    }
    let now = cache::now_us();
    let ttl = after(now, config.system_operation_ttl_seconds);
    let prepared = match prepared {
        Ok((value, dir)) => {
            let authorized = Request::new(&mut tx, who, key, &action).await;
            match authorized {
                Ok(current)
                    if current.scope == request.scope
                        && (key.is_empty() || current.fingerprint == request.fingerprint) =>
                {
                    if let Some(dir) = dir {
                        switch::journal(
                            &mut tx,
                            dir,
                            exe.ok_or_else(unavailable)?,
                            matches!(&action,Action::Rollback(v) if v.is_empty()),
                        )
                        .await
                        .map(|_| value)
                        .map_err(|_| failure("cannot journal installation switch"))
                    } else {
                        Ok(value)
                    }
                }
                Ok(_) => Err(proxies::Error::Denied.into_response()),
                Err(e) => Err(e),
            }
        }
        Err(e) => Err(e),
    };
    if !key.is_empty() {
        match &prepared {
            Ok(value) => {
                let envelope = store
                    .archive_seal(
                        &request.aad(),
                        &serde_json::to_vec(value).map_err(|_| unavailable())?,
                    )
                    .map_err(|_| unavailable())?;
                record(&mut tx, &request, "succeeded", None, ttl, Some(&envelope)).await?;
            }
            Err(_) => {
                record(
                    &mut tx,
                    &request,
                    "failed_retryable",
                    Some(after(now, config.failed_retry_backoff_seconds)),
                    ttl,
                    None,
                )
                .await?
            }
        }
    }
    tx.commit().await.map_err(|_| unavailable())?;
    let value = prepared?;
    if let Some(path) = exe {
        store
            .recover_system_install(path)
            .await
            .map_err(|_| failure("installation switch pending recovery"))?;
    }
    Ok(success(value, false))
}

pub(super) async fn rollback(
    State(store): State<Store>,
    who: AdminCredential,
    exe: Option<Extension<PathBuf>>,
    Extension(lock): Extension<super::RefreshLock>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let version = if body.is_empty() {
        String::new()
    } else {
        #[derive(serde::Deserialize, Default)]
        struct Target {
            #[serde(default, alias = "Version")]
            version: Option<String>,
        }
        match serde_json::from_slice::<Option<Target>>(&body) {
            Ok(target) => target
                .unwrap_or_default()
                .version
                .unwrap_or_default()
                .trim()
                .to_owned(),
            Err(_) => return error(StatusCode::BAD_REQUEST, "invalid request body"),
        }
    };
    dispatch(store, who, headers, exe, lock, Action::Rollback(version)).await
}
