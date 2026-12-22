//! Login projection for a disposable in-memory database. Never attach the live database here.
use super::{openings, preflight::Report, stage::Stage};
use anyhow::{Context, Result, ensure};
use easyapi::{
    Store,
    wallet::{Amount, Balances},
};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(super) async fn copy_user(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    row: &Value,
    opening: &Balances,
    sums: &mut [Amount; 5],
) -> Result<()> {
    let text = |key: &str| row[key].as_str().context("missing identity text");
    let number = |key: &str| row[key].as_i64().context("missing identity limit");
    let bound = row["totp_enabled"]
        .as_bool()
        .context("missing factor state")?;
    let source = text("signup_source")?;
    sqlx::query("INSERT INTO users(id,email,password_hash,role,status,username,concurrency,rpm_limit,created_at,updated_at,deleted_at,totp_enabled,last_login_at,signup_source) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
        .bind(id).bind(text("email")?).bind(text("password_hash")?).bind(text("role")?).bind(text("status")?)
        .bind(text("username")?).bind(number("concurrency")?).bind(number("rpm_limit")?).bind(text("created_at")?)
        .bind(text("updated_at")?).bind(row["deleted_at"].as_str()).bind(bound).bind(row["last_login_at"].as_str())
        .bind(source).execute(&mut *db).await.context("cannot project rehearsal identity")?;
    let addresses = super::notice_emails::user_recipients(text("balance_notify_extra_emails")?)
        .context("invalid staged user notification recipients")?;
    let notices = serde_json::to_string(&addresses)?;
    let enabled = row["balance_notify_enabled"]
        .as_bool()
        .context("missing notice state")?;
    let threshold_type = text("balance_notify_threshold_type")?;
    let threshold = row["balance_notify_threshold"]
        .as_number()
        .map(ToString::to_string);
    sqlx::query("UPDATE user_directory_profiles SET notes=?,last_active_at=?,notify_enabled=?,threshold_type=?,threshold_value=?,notice_emails=? WHERE user_id=?")
        .bind(text("notes")?).bind(row["last_active_at"].as_str())
        .bind(enabled).bind(threshold_type).bind(&threshold).bind(&notices).bind(id)
        .execute(&mut *db).await.context("cannot project administrator directory fields")?;
    let verified: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users u JOIN user_directory_profiles d ON d.user_id=u.id
         WHERE u.id=? AND u.email=? COLLATE BINARY AND u.password_hash=? AND u.role=? AND u.status=?
           AND u.username=? AND u.concurrency=? AND u.rpm_limit=? AND u.created_at=? AND u.updated_at=?
           AND u.deleted_at IS ? AND u.totp_enabled=? AND u.last_login_at IS ? AND u.signup_source=?
           AND d.notes=? AND d.last_active_at IS ? AND d.notify_enabled=? AND d.threshold_type=?
           AND d.threshold_value IS ? AND d.notice_emails=?)",
    )
    .bind(id)
    .bind(text("email")?)
    .bind(text("password_hash")?)
    .bind(text("role")?)
    .bind(text("status")?)
    .bind(text("username")?)
    .bind(number("concurrency")?)
    .bind(number("rpm_limit")?)
    .bind(text("created_at")?)
    .bind(text("updated_at")?)
    .bind(row["deleted_at"].as_str())
    .bind(bound)
    .bind(row["last_login_at"].as_str())
    .bind(source)
    .bind(text("notes")?)
    .bind(row["last_active_at"].as_str())
    .bind(enabled)
    .bind(threshold_type)
    .bind(&threshold)
    .bind(&notices)
    .fetch_one(&mut *db)
    .await
    .context("cannot verify projected directory fields")?;
    ensure!(
        verified,
        "user login or directory projection differs from the staged profile"
    );
    if bound {
        let raw = zeroize::Zeroizing::new(
            hex::decode(text("easyapi_totp_seed_hex")?).context("invalid factor encoding")?,
        );
        let ts = chrono::DateTime::parse_from_rfc3339(text("totp_enabled_at")?)
            .context("invalid factor timestamp")?
            .timestamp();
        store.install_rehearsal_factor(db, id, &raw, ts).await?;
    }
    // The native user trigger created the sole wallet; replace its zeros, never add a payment.
    let changed = sqlx::query("UPDATE wallet_balances SET recharge_balance=?,bonus_balance=?,frozen_recharge_balance=?,frozen_bonus_balance=?,total_recharged=? WHERE user_id=? AND staged_id IS NULL")
        .bind(&opening.recharge_balance).bind(&opening.bonus_balance).bind(&opening.frozen_recharge_balance)
        .bind(&opening.frozen_bonus_balance).bind(&opening.total_recharged).bind(id)
        .execute(&mut *db).await.context("cannot project rehearsal opening")?.rows_affected();
    let installed:Balances=sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance,total_recharged FROM wallet_balances WHERE user_id=?")
        .bind(id).fetch_one(db).await.context("cannot verify projected wallet")?;
    ensure!(
        changed == 1 && installed == *opening,
        "rehearsal wallet differs from pending opening"
    );
    openings::accumulate(sums, &installed)
}

pub(super) async fn run(
    mut stage: Stage,
    mut source: SqliteConnection,
    mut report: Report,
    output: Option<super::candidate::Output<'_>>,
    old: Option<&ring::aead::LessSafeKey>,
) -> Result<bool> {
    let mode = stage.mode;
    let draft = output.map(super::candidate::Draft::new).transpose()?;
    let (store, pool) = match &draft {
        Some(draft) => Store::candidate_projection(&draft.key()).await,
        None => Store::login_rehearsal().await,
    }
    .context("cannot create private projection")?;
    let mut copy = pool.begin().await.context("cannot begin rehearsal")?;
    let stats = stage
        .apply(&mut source, &report.wallet, Some((&store, &mut copy)))
        .await?;
    drop(source);
    if stats.conflicts > 0 {
        copy.rollback().await.context("cannot discard rehearsal")?;
        report.issues.insert(
            if draft.is_some() {
                "candidate_conflicts"
            } else {
                "rehearsal_conflicts"
            },
            stats.conflicts,
        );
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(false);
    }
    // No portable upstream last-used step: retire the entire old acceptance window.
    let barrier: i64 = sqlx::query_scalar("SELECT unixepoch()/30+1")
        .fetch_one(&mut *copy)
        .await
        .context("cannot establish factor barrier")?;
    let finalized = sqlx::query("UPDATE totp_factors SET last_step=? WHERE last_step=?")
        .bind(barrier)
        .bind(i64::MAX)
        .execute(&mut *copy)
        .await
        .context("cannot set factor replay barrier")?
        .rows_affected();
    let aligned: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT 1 FROM users u LEFT JOIN totp_factors f ON f.user_id=u.id
         WHERE u.totp_enabled <> (f.user_id IS NOT NULL) OR f.last_step <> ?)",
    )
    .bind(barrier)
    .fetch_one(&mut *copy)
    .await
    .context("cannot verify factor replay barrier")?;
    ensure!(
        finalized == report.totp_bound && aligned,
        "projected two-factor bindings differ"
    );
    if mode == super::Mode::RehearseKeys {
        ensure!(
            Some(stats.verified_personal_keys)
                == report
                    .linked_rows
                    .get("api_keys")
                    .and_then(|n| u64::try_from(*n).ok()),
            "verified personal key count differs from source"
        );
    }
    if draft.is_some() {
        super::candidate::seal(&mut copy, &report).await?;
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM email_login_identities")
            .fetch_one(&mut *copy)
            .await?;
        ensure!(
            report.linked_rows.get("email_login_identities") == Some(&n),
            "candidate email ownership count mismatch"
        );
        let oauth: i64 = sqlx::query_scalar("SELECT count(*) FROM email_oauth_identities")
            .fetch_one(&mut *copy)
            .await?;
        ensure!(
            report.linked_rows.get("email_oauth_identities") == Some(&oauth),
            "candidate email OAuth identity count mismatch"
        );
        let oidc: i64 = sqlx::query_scalar("SELECT count(*) FROM oidc_oauth_identities")
            .fetch_one(&mut *copy)
            .await?;
        ensure!(
            report.linked_rows.get("oidc_oauth_identities") == Some(&oidc),
            "candidate OIDC ownership count mismatch"
        );
        sqlx::query("INSERT INTO legacy_oidc_identity_manifest(singleton,source_id,identity_rows) VALUES(1,?,?)")
            .bind(&stage.source).bind(oidc).execute(&mut *copy).await?;
        let dingtalk: i64 = sqlx::query_scalar("SELECT count(*) FROM dingtalk_oauth_identities")
            .fetch_one(&mut *copy)
            .await?;
        ensure!(
            report.linked_rows.get("dingtalk_oauth_identities") == Some(&dingtalk),
            "candidate DingTalk ownership count mismatch"
        );
        sqlx::query("INSERT INTO legacy_dingtalk_identity_manifest(singleton,source_id,identity_rows) VALUES(1,?,?)")
            .bind(&stage.source).bind(dingtalk).execute(&mut *copy).await?;
        let (emails, extra_channels): (i64,i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM email_identity_documents), (SELECT count(*) FROM admin_identity_channels)")
            .fetch_one(&mut *copy).await?;
        ensure!(
            report.linked_rows.get("email_identity_documents") == Some(&emails)
                && report.linked_rows.get("admin_identity_channels") == Some(&extra_channels),
            "candidate administrative identity count mismatch"
        );
        sqlx::query("INSERT INTO legacy_admin_identity_manifest VALUES(1,?,?,?)")
            .bind(&stage.source)
            .bind(emails)
            .bind(extra_channels)
            .execute(&mut *copy)
            .await?;
        let (identities, channels): (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM wechat_oauth_identities),
                    (SELECT count(*) FROM wechat_oauth_channels)",
        )
        .fetch_one(&mut *copy)
        .await?;
        ensure!(
            report.linked_rows.get("wechat_oauth_identities") == Some(&identities)
                && report.linked_rows.get("wechat_oauth_channels") == Some(&channels),
            "candidate WeChat ownership count mismatch"
        );
        sqlx::query("INSERT INTO legacy_wechat_identity_manifest(singleton,source_id,identity_rows,channel_rows) VALUES(1,?,?,?)")
            .bind(&stage.source).bind(identities).bind(channels).execute(&mut *copy).await?;
        sqlx::query("INSERT INTO legacy_email_identity_manifest(singleton,source_id,source_rows,oauth_source_rows) VALUES(1,?,?,?)").bind(&stage.source).bind(n).bind(oauth).execute(&mut *copy).await?;
    }
    copy.commit()
        .await
        .context("cannot finalize private rehearsal")?;
    if let Some(draft) = draft {
        let (
            audit,
            errors,
            wallet,
            grants,
            holds,
            orders,
            stock,
            config,
            creation,
            pending,
            cards,
            reset_keys,
            weekly_keys,
            issue_keys,
            extend_keys,
            scoped_replays,
            action_keys,
        ) = draft.finish(&pool, &store, &mut stage, old).await?;
        let channel_counts: std::collections::BTreeMap<_, _> = super::model_channels::TABLES
            .into_iter()
            .map(|table| (table, report.linked_rows[table]))
            .collect();
        let published = matches!(output, Some(super::candidate::Output::Publish(_)));
        let mut summary = serde_json::json!({
            "scope":report.scope,
            "users":stats.inserted,
            "verified_totp_bindings":finalized,
            "verified_personal_keys":stats.verified_personal_keys,
            "personal_keys":report.linked_rows["api_keys"],
            "monitor_history_rows":super::monitor_history::counts(&report.linked_rows),
            "ops_error_detail_rows":report.linked_rows["ops_archived_error_details"],
            "ops_error_resolution_rows":report.linked_rows["ops_error_resolutions"],
            "ops_request_error_rows":report.linked_rows["ops_imported_errors"],
            "ops_system_log_rows":report.linked_rows["ops_system_logs"],
            "ops_log_cleanup_audit_rows":report.linked_rows["ops_system_log_cleanup_audits"],
            "ops_unowned_count_error_rows":report.linked_rows["ops_unowned_count_errors"],
            "legacy_monitor_probe_rows":report.linked_rows["channel_monitor_histories"],
            "legacy_monitor_daily_rows":report.linked_rows["channel_monitor_daily_rollups"],
            "legacy_monitor_watermark_rows":report.linked_rows["channel_monitor_aggregation_watermark"],
            "ops_ingress_reject_rows":report.linked_rows["ops_ingress_reject_aggregates"],
            "ops_hourly_rows":report.linked_rows["ops_metrics_hourly"],
            "ops_daily_rows":report.linked_rows["ops_metrics_daily"],
            "ops_system_metric_rows":report.linked_rows["ops_system_metrics"],
            "ops_heartbeat_rows":report.linked_rows["ops_job_heartbeats"],
            "ops_alert_event_rows":report.linked_rows["ops_alert_events"],
            "ops_alert_silence_rows":report.linked_rows["ops_alert_silences"],
            "ops_alert_rule_rows":report.linked_rows["ops_alert_rules"],
            "monitor_error_inputs":report.linked_rows["monitor_imported_errors"],
            "monitor_error_samples":report.linked_rows["monitor_error_samples"],
            "monitor_config_rows":report.linked_rows["channel_monitor_v2_config"],
            "channel_counts":channel_counts,
            "usage_records":audit.records,
            "setting_rows_audit":stage.setting_rows_audit,
            "provider_default_grant_records":report.linked_rows["user_provider_default_grants"],
            "mcp_grant_records":report.linked_rows["mcp_oauth_grants"],
            "avatar_records":report.linked_rows["user_avatars"],
            "attribute_audit":{"definitions":report.linked_rows["user_attribute_definitions"],
            "values":report.linked_rows["user_attribute_values"]},
            "last_step":barrier,
            "inputs_written":0,
            "published":published
        });
        summary["tls_profile_references"] = serde_json::to_value(&report.tls_profile_references)?;
        summary["linked_rows"] = serde_json::to_value(&report.linked_rows)?;
        summary["antigravity_internal_error_audit"] =
            serde_json::to_value(&stage.antigravity_internal_errors)?;
        summary["openai_selection_audit"] = serde_json::to_value(&stage.openai_selections)?;
        summary["anthropic_capacity_audit"] = serde_json::to_value(&stage.anthropic_capacity)?;
        summary["live_cache_audit"] = serde_json::to_value(&stage.live_cache_audit)?;
        summary["image_cache_audit"] = serde_json::to_value(&stage.image_cache_audit)?;
        summary["video_cache_audit"] = serde_json::to_value(&stage.video_cache_audit)?;
        summary["usage_billing_key_audit"] = serde_json::to_value(stage.billing_dedup)?;
        summary["voice_charge_audit"] = serde_json::to_value(&stage.voice_charge_audit)?;
        summary["moderation_cache_audit"] = serde_json::to_value(&stage.moderation_cache_audit)?;
        summary["web_search_audit"] = serde_json::to_value(&stage.web_search_audit)?;
        summary["security_settings_audit"] = serde_json::to_value(&stage.security_settings_audit)?;
        summary["usage_audit"] = serde_json::to_value(audit)?;
        summary["error_audit"] = serde_json::to_value(errors)?;
        summary["wallet_history_audit"] = serde_json::to_value(wallet)?;
        summary["wallet_grant_audit"] = serde_json::to_value(grants)?;
        summary["wallet_hold_audit"] = serde_json::to_value(holds)?;
        summary["payment_order_audit"] = serde_json::to_value(orders)?;
        summary["stock_inventory_audit"] = serde_json::to_value(stock)?;
        summary["payment_config_audit"] = serde_json::to_value(config)?;
        summary["creation_defaults_audit"] = serde_json::to_value(creation)?;
        summary["pending_subscription_audit"] = serde_json::to_value(pending)?;
        summary["reset_card_audit"] = serde_json::to_value(cards)?;
        summary["reset_replay_audit"] = serde_json::to_value(reset_keys)?;
        summary["admin_weekly_replay_audit"] = serde_json::to_value(weekly_keys)?;
        summary["admin_issue_replay_audit"] = serde_json::to_value(issue_keys)?;
        summary["account_import_replay_audit"] =
            serde_json::to_value(&stage.account_import_replay_audit)?;
        summary["admin_balance_replay_audit"] =
            serde_json::to_value(&stage.admin_balance_replay_audit)?;
        summary["admin_extend_replay_audit"] = serde_json::to_value(extend_keys)?;
        summary["scoped_admin_replay_audit"] = serde_json::to_value(scoped_replays)?;
        summary["admin_bulk_action_replay_audit"] = serde_json::to_value(action_keys)?;
        println!("{summary}");
    } else {
        serve(store, stats.inserted, barrier, mode).await?;
    }
    Ok(true)
}

#[cfg(unix)]
async fn serve(store: Store, users: u64, last_step: i64, mode: super::Mode) -> Result<()> {
    use std::{io::Write, os::unix::fs::PermissionsExt, time::Duration};
    let private = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .context("cannot create private rehearsal socket directory")?;
    let socket = private.path().join("login.sock");
    let listener =
        tokio::net::UnixListener::bind(&socket).context("cannot bind private rehearsal socket")?;
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut interrupt = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let router = if mode.with_access() {
        easyapi::group_rehearsal_router(
            store,
            easyapi::deployment_timezone()?,
            mode == super::Mode::RehearseKeys,
        )
    } else {
        easyapi::login_rehearsal_router(store)
    };
    println!(
        "{}",
        serde_json::json!({"scope":if mode == super::Mode::RehearseKeys {"isolated_personal_key_rehearsal_only"}else if mode.with_access() {"isolated_group_access_rehearsal_only"}else{"isolated_login_rehearsal_only"},"users":users,"target_writes":0,"socket":socket,"last_step":last_step})
    );
    std::io::stdout().flush()?;
    tokio::select! {
        r = axum::serve(listener,router) => r.context("private rehearsal server failed")?,
        _ = tokio::time::sleep(Duration::from_secs(300)) => (),
        _ = term.recv() => (),
        _ = interrupt.recv() => (),
    }
    Ok(())
}

#[cfg(not(unix))]
async fn serve(_: Store, _: u64, _: i64, _: super::Mode) -> Result<()> {
    anyhow::bail!("login rehearsal requires private Unix sockets")
}
