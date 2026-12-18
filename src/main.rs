use std::{env, net::SocketAddr, path::PathBuf};

fn main() -> anyhow::Result<()> {
    let executable = env::current_exe()?;
    loop {
        // Keep the service lease until the old runtime has released its connections and tasks.
        let mut guard = None;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?;
        if !runtime.block_on(run(&mut guard, &executable))? {
            return Ok(());
        }
        reload_process(&executable)?;
    }
}

#[cfg(unix)]
fn reload_process(executable: &std::path::Path) -> anyhow::Result<()> {
    use std::os::unix::process::CommandExt;
    Err(std::process::Command::new(executable).exec().into())
}
#[cfg(not(unix))]
fn reload_process(_: &std::path::Path) -> anyhow::Result<()> {
    Ok(())
}

async fn run(
    guard: &mut Option<std::fs::File>,
    executable: &std::path::Path,
) -> anyhow::Result<bool> {
    let path = PathBuf::from(env::var_os("EASYAPI_DATA_DIR").unwrap_or_else(|| "data".into()));
    let key = env::var_os("EASYAPI_SIGNING_KEY_FILE").map(PathBuf::from);
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => {}
        [cmd, file] if cmd == "backup" => {
            let live = path.join("easyapi.sqlite");
            let default = live.with_added_extension("session-key");
            easyapi::backup::snapshot(&live, file.as_ref(), key.as_deref().unwrap_or(&default))
                .await?;
            println!("Verified SQLite snapshot created; back up the signing key separately.");
            return Ok(false);
        }
        [cmd, file, target] if cmd == "restore" => {
            let key = key.ok_or_else(|| {
                anyhow::anyhow!(
                    "restore requires EASYAPI_SIGNING_KEY_FILE pointing to the original key"
                )
            })?;
            easyapi::backup::restore(file.as_ref(), target.as_ref(), &key).await?;
            println!("Restored SQLite data in the new directory; sign in again.");
            return Ok(false);
        }
        _ => anyhow::bail!(
            "usage: easyapi | easyapi backup NEW_SNAPSHOT | easyapi restore SNAPSHOT NEW_DATA_DIR"
        ),
    }
    let frontend = match env::var("SERVER_FRONTEND_URL") {
        Ok(raw) => easyapi::FrontendUrl::from_config(&raw)?,
        Err(env::VarError::NotPresent) => None,
        Err(_) => anyhow::bail!("invalid SERVER_FRONTEND_URL encoding"),
    };
    std::fs::create_dir_all(&path)?;
    *guard = Some(easyapi::backup::enter_service(
        &path.join("easyapi.sqlite"),
        key.as_deref(),
    )?);
    let store = easyapi::Store::open_with_key(&path.join("easyapi.sqlite"), key.as_deref())
        .await?
        .with_legacy_gemini_config()?;
    // Load the price catalog before binding as on normal startup. A slow mirror
    // must not stall the browser's redirect to login after installation commits.
    store.initialize_model_prices().await;
    let addr: SocketAddr = env::var("EASYAPI_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!("EasyApi listening on {}", listener.local_addr()?);
    let zone = easyapi::deployment_timezone()?;
    let origin = env::var_os("EASYAPI_ANTHROPIC_ORIGIN")
        .map(|v| {
            v.into_string()
                .map_err(|_| anyhow::anyhow!("invalid upstream origin"))
        })
        .transpose()?;
    let reserve = store.minimum_balance_reserve()?;
    let paid = match env::var_os("EASYAPI_PAID_MESSAGES")
        .as_deref()
        .and_then(|s| s.to_str())
    {
        None | Some("0") => false,
        Some("1") => true,
        _ => anyhow::bail!("EASYAPI_PAID_MESSAGES must be 0 or 1"),
    };
    let warmup = env::var("EASYAPI_OPENAI_WS_WARMUP").unwrap_or_else(|_| "0".into());
    anyhow::ensure!(
        matches!(warmup.as_str(), "0" | "1"),
        "EASYAPI_OPENAI_WS_WARMUP must be 0 or 1"
    );
    let ws_origin = env::var("EASYAPI_OPENAI_ORIGIN").ok();
    let paid_ws = match env::var("EASYAPI_OPENAI_WS_PAID_TEXT").as_deref() {
        Ok("1") => true,
        Ok("0") | Err(env::VarError::NotPresent) => false,
        _ => anyhow::bail!("EASYAPI_OPENAI_WS_PAID_TEXT must be 0 or 1"),
    };
    let ws_origin = ws_origin.as_deref().filter(|s| !s.is_empty());
    let ws = match env::var("EASYAPI_OPENAI_WS_MAX_TOTAL") {
        Ok(raw) => easyapi::OpenAiWsConfig::new(warmup == "1", raw.parse()?, ws_origin)?,
        Err(env::VarError::NotPresent) => {
            easyapi::OpenAiWsConfig::from_deployment(warmup == "1", ws_origin)?
        }
        Err(error) => return Err(error.into()),
    }
    .with_paid_text(paid_ws);
    let cleanup_zone = store.cleanup_timezone(zone);
    let shutdown_store = store.clone();
    let worker_store = store.clone();
    let trusted_proxies = match env::var("SERVER_TRUSTED_PROXIES") {
        Ok(value) => value.parse().unwrap_or_else(|_| {
            eprintln!("Invalid SERVER_TRUSTED_PROXIES; using direct peer addresses");
            easyapi::TrustedProxies::default()
        }),
        Err(env::VarError::NotPresent) => easyapi::TrustedProxies::default(),
        Err(_) => anyhow::bail!("invalid SERVER_TRUSTED_PROXIES encoding"),
    };
    let web_root = env::var_os("EASYAPI_WEB_DIR").map(PathBuf::from);
    let Some(listener) =
        easyapi::serve_initial_setup(&store, listener, web_root.as_deref(), shutdown()).await?
    else {
        return Ok(false);
    };
    store.recover_system_install(executable).await?;
    let generation = store.restart_generation().await?;
    store.initialize_runtime_logging().await?;
    easyapi::recover_message_charges(&store).await?;
    let app = easyapi::router_with_transports(
        store,
        zone,
        origin.as_deref().filter(|s| !s.is_empty()),
        &reserve,
        paid,
        ws,
    )?;
    let app = app
        .layer(axum::Extension(trusted_proxies))
        .layer(axum::Extension(executable.to_owned()));
    let app = match frontend {
        Some(url) => app.layer(axum::Extension(url)),
        None => app,
    };
    let app = match web_root {
        Some(dir) => easyapi::web::with_web(app, dir),
        None => app,
    };
    let (stop_logs, log_worker) = shutdown_store.start_system_logs()?;
    let worker = tokio::spawn(async move {
        use tokio::time::{Duration, MissedTickBehavior, interval, timeout};
        let mut cursor = String::new();
        let mut recovery = interval(Duration::from_secs(15));
        let mut expiry = interval(Duration::from_secs(60));
        recovery.set_missed_tick_behavior(MissedTickBehavior::Skip);
        expiry.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let recover = async {
            loop {
                recovery.tick().await;
                if easyapi::recover_default_subscriptions(&worker_store, zone, &mut cursor)
                    .await
                    .is_err()
                {
                    worker_store.log_warning(
                        "subscription.defaults",
                        "Default subscription maintenance deferred",
                    );
                }
            }
        };
        let scan = async {
            loop {
                expiry.tick().await;
                if !matches!(
                    timeout(
                        Duration::from_secs(10),
                        easyapi::expire_and_activate(&worker_store, zone)
                    )
                    .await,
                    Ok(Ok(()))
                ) {
                    worker_store
                        .log_warning("subscription.expiry", "Subscription expiry scan deferred");
                }
                if !matches!(
                    timeout(Duration::from_secs(10), worker_store.expire_live_records()).await,
                    Ok(Ok(()))
                ) {
                    worker_store.log_warning("gateway.live", "Live retention scan deferred");
                }
            }
        };
        let proxy_scan = async {
            let mut ticks = interval(Duration::from_secs(60));
            ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                ticks.tick().await;
                if !matches!(
                    timeout(
                        Duration::from_secs(10),
                        easyapi::expire_proxies(&worker_store)
                    )
                    .await,
                    Ok(Ok(()))
                ) {
                    worker_store.log_warning("proxy.expiry", "Proxy expiry scan deferred");
                }
            }
        };
        tokio::join!(
            recover,
            scan,
            proxy_scan,
            worker_store.run_scheduler_outbox(),
            worker_store.run_account_oauth_expiry(),
            worker_store.run_backup_recovery(),
            worker_store.run_backup_schedule(zone),
            worker_store.run_log_settings_refresh(),
            worker_store.run_ops_cleanup(cleanup_zone),
            worker_store.run_moderation_cleanup(zone),
            worker_store.run_ops_metrics(),
            worker_store.run_ops_aggregation(),
            worker_store.run_dashboard_aggregation(zone),
            worker_store.run_usage_cleanup(zone),
            worker_store.run_group_usage_rollups(zone),
            worker_store.run_ops_alerts(),
            worker_store.run_dingtalk_profile_sync(),
            worker_store.run_model_price_refresh(),
            worker_store.run_codex_version_sync(),
            easyapi::run_scheduled_account_tests(&worker_store, zone),
            easyapi::run_billing_probes(&worker_store),
            easyapi::run_quota_alerts(&worker_store),
            easyapi::run_balance_alerts(&worker_store),
            easyapi::run_payment_expiry_in_zone(&worker_store, zone),
            easyapi::run_payment_reconciliation(&worker_store, zone),
            easyapi::run_expiry_reminders(&worker_store, zone),
            easyapi::run_audit_retention(&worker_store)
        );
    });
    let (stop_ingress, ingress_worker) = shutdown_store.start_ingress_rejections()?;
    let (stop_prompt, prompt_worker) = shutdown_store.start_prompt_audit_worker();
    let (drain, restoring) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        tokio::select! {_=shutdown()=>{},_=restoring=>{}}
    })
    .into_future();
    tokio::pin!(server);
    let (served, restart) = tokio::select! {
        result=&mut server=>(result,false),
        _=shutdown_store.wait_for_service_reload(Some(generation))=>{
            let _=drain.send(());
            let result=tokio::time::timeout(std::time::Duration::from_secs(30),&mut server).await.unwrap_or(Ok(()));
            (result,true)
        }
    };
    let flush = async move {
        let _ = stop_prompt.send(());
        let _ = stop_ingress.send(());
        let flushed = ingress_worker.await;
        worker.abort();
        let _ = worker.await;
        prompt_worker.await?;
        shutdown_store.drain_moderation_events().await;
        let _ = stop_logs.send(());
        log_worker.await?;
        served?;
        flushed??;
        Ok::<(), anyhow::Error>(())
    };
    if restart {
        if !matches!(
            tokio::time::timeout(std::time::Duration::from_secs(30), flush).await,
            Ok(Ok(()))
        ) {
            eprintln!("Restart continuing after service drain");
        }
        return Ok(true);
    }
    flush.await?;
    Ok(false)
}

async fn shutdown() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
