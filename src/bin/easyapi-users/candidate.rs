//! Publish a verified panel projection as a new directory. Never open an input for writing.
use super::preflight::Report;
use anyhow::{Context, Result, ensure};
use sqlx::{SqliteConnection, SqlitePool};
use std::{
    fs,
    io::Seek,
    path::{Path, PathBuf},
};

pub(super) fn check_destination(path: &Path) -> Result<()> {
    ensure!(
        cfg!(any(target_os = "linux", target_os = "macos")),
        "atomic candidate publishing requires Linux or macOS"
    );
    ensure!(path.file_name().is_some(), "invalid candidate destination");
    match fs::symlink_metadata(path) {
        Ok(_) => anyhow::bail!("destination already exists"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).context("cannot inspect candidate destination"),
    }
}

#[derive(Clone, Copy)]
pub(super) enum Output<'a> {
    Verify,
    Publish(&'a Path),
}

pub(super) struct Draft {
    tmp: tempfile::TempDir,
    dest: Option<PathBuf>,
}

impl Draft {
    pub fn new(output: Output<'_>) -> Result<Self> {
        let dest = match output {
            Output::Verify => None,
            Output::Publish(path) => Some(path),
        };
        let parent = match dest {
            None => std::env::temp_dir(),
            Some(dest) => dest
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .canonicalize()
                .context("candidate parent must already exist")?,
        };
        let mut builder = tempfile::Builder::new();
        builder.prefix(".easyapi-candidate-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let tmp = builder
            .tempdir_in(&parent)
            .context("cannot create private candidate workspace")?;
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        for sub in ["secrets", "data"] {
            dir.create(tmp.path().join(sub))?;
        }
        Ok(Self {
            tmp,
            dest: dest
                .map(|path| {
                    path.file_name()
                        .map(|name| parent.join(name))
                        .context("invalid candidate destination")
                })
                .transpose()?,
        })
    }

    pub fn key(&self) -> PathBuf {
        self.tmp.path().join("secrets/session-key")
    }

    pub async fn finish(
        self,
        pool: &SqlitePool,
        store: &easyapi::Store,
        stage: &mut super::stage::Stage,
        old: Option<&ring::aead::LessSafeKey>,
    ) -> Result<(
        super::archive::Audit,
        super::error_archive::Audit,
        super::wallet_history::Audit,
        super::wallet_grants::Audit,
        super::wallet_holds::Audit,
        super::payment_orders::Audit,
        super::stock_inventory::Audit,
        super::payment_config::Audit,
        super::creation_defaults::Audit,
        super::pending_subscriptions::Audit,
        super::reset_cards::Audit,
        super::reset_replays::Audit,
        super::reset_replays::Audit,
        super::reset_replays::Audit,
        super::reset_replays::Audit,
        super::reset_replays::Audit,
        super::reset_replays::Audit,
    )> {
        let path = self.tmp.path().join("data/easyapi.sqlite");
        let mut open = fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o600);
        }
        let file = open.create_new(true).write(true).open(&path)?;
        sqlx::query("VACUUM INTO ?")
            .bind(path.to_str().context("candidate path must be UTF-8")?)
            .execute(pool)
            .await
            .context("cannot export completed projection")?;
        let audit = stage.install_history(&path).await?;
        let errors = stage.install_errors(&path).await?;
        let wallet = stage.install_wallet_history(&path).await?;
        let grants = stage.install_grants(&path).await?;
        let holds = stage.install_holds(&path).await?;
        let orders = stage.install_orders(&path, store).await?;
        let stock = stage.install_stock(&path).await?;
        let config = stage.install_payment_config(&path, store).await?;
        stage.install_directory_records(&path).await?;
        stage.install_mcp_credentials(&path, store).await?;
        stage.install_dashboard_aggregation(&path).await?;
        stage.install_usage_cleanup(&path, store).await?;
        stage.install_cleanup_replays(&path, store).await?;
        stage.install_balance_replays(&path, store).await?;
        stage.install_claude_resets(&path, store).await?;
        stage.install_account_import_replays(&path).await?;
        stage.install_group_duplicate_replays(&path, store).await?;
        stage.install_restart_replays(&path).await?;
        stage.install_system_release_replays(&path, store).await?;
        stage.install_backup_records(&path, store).await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::PLATFORM_PRESENTATION_KEYS
                    .into_iter()
                    .map(String::from),
                "platform_presentation_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::LOGIN_AGREEMENT_KEYS
                    .into_iter()
                    .map(String::from),
                "login_agreement_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::MODEL_PLAZA_KEYS
                    .into_iter()
                    .map(String::from),
                "model_plaza_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::AVAILABLE_CHANNEL_KEYS
                    .into_iter()
                    .map(String::from),
                "available_channel_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::MONITOR_SETTINGS_KEYS
                    .into_iter()
                    .map(String::from),
                "channel_monitor_settings",
            )
            .await?;
        stage.install_panel_rate_limit(&path).await?;
        stage
            .install_setting_rows(
                &path,
                std::iter::once("gemini_quota_policy".to_owned()),
                "gemini_quota_settings",
            )
            .await?;
        stage.install_account_profit(&path).await?;
        for archive in super::fingerprint_history::Archive::ALL {
            archive.install(stage, &path, store).await?;
        }
        stage.install_account_reasons(&path, store).await?;
        stage.install_account_routes(&path, store).await?;
        stage.install_linked_shadows(&path, store).await?;
        use super::account_observations::Observations;
        for archive in [
            Observations::Ollama,
            Observations::Billing,
            Observations::Fingerprint,
        ] {
            archive.install(stage, &path, store).await?;
        }
        stage
            .install_setting_rows(
                &path,
                std::iter::once(easyapi::Store::BILLING_PROBE_SETTINGS.to_owned()),
                "legacy_billing_probe_settings",
            )
            .await?;
        {
            let mut db = super::archive::open_copy(&path).await?;
            easyapi::Store::restore_billing_probe_settings(&mut db).await?;
        }
        stage.install_ops_alert_rules(&path).await?;
        stage.install_ops_alert_history(&path).await?;
        stage.install_billing_keys(&path, store).await?;
        stage.install_live_identities(&path, store).await?;
        {
            use sqlx::Connection;
            let mut db = super::archive::open_copy(&path).await?;
            let mut tx = db.begin().await?;
            let hashes = stage.install_moderation_hashes(&mut tx).await?;
            tx.commit().await?;
            stage.moderation_cache_audit = Some(super::prompt_cache::CacheAudit {
                redis_supplied: hashes.is_some(),
                flagged_hashes: hashes,
            });
        }
        stage.install_monitor_config(&path).await?;
        stage.install_monitor_errors(&path).await?;
        stage.install_monitor_history(&path).await?;
        stage.install_account_groups(&path).await?;
        stage.install_video_cache(&path, store).await?;
        stage.install_image_cache(&path, store).await?;
        stage.install_openai_selections(&path).await?;
        stage.install_anthropic_capacity(&path, store).await?;
        stage.install_internal_errors(&path).await?;
        stage.install_voice_charges(&path, store).await?;
        stage.install_model_channels(&path).await?;
        if let Some(audit) = &mut stage.live_cache_audit {
            let mut db = super::archive::open_copy(&path).await?;
            let preview = store
                .preview_live_prices(&mut db, stage.source.parse()?)
                .await?;
            audit.pending_price_preview = Some(serde_json::to_value(preview)?);
        }
        stage.install_error_rules(&path).await?;
        stage.install_passkeys(&path, store).await?;
        stage.install_platform_quotas(&path).await?;
        stage.install_balance_notices(&path).await?;
        stage.install_quota_notices(&path).await?;
        stage.install_expiry_notice(&path).await?;
        stage.install_public_oidc(&path).await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::ANTHROPIC_GATEWAY_KEYS
                    .into_iter()
                    .map(str::to_owned),
                "anthropic_gateway_settings",
            )
            .await?;
        if let Some(timestamp) = stage.claude_version_synced_at {
            let mut db = super::archive::open_copy(&path).await?;
            let actual: i64 = sqlx::query_scalar("UPDATE anthropic_gateway_settings SET synced_at=? WHERE name='claude_code_client_version_synced' AND synced_at IS NULL RETURNING synced_at")
                .bind(timestamp).fetch_one(&mut db).await?;
            ensure!(actual == timestamp, "synced version timestamp mismatch");
        }
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::MODEL_FALLBACK_KEYS
                    .into_iter()
                    .map(str::to_owned),
                "model_fallback_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::CODEX_VERSION_KEYS
                    .into_iter()
                    .map(str::to_owned),
                "codex_version_settings",
            )
            .await?;
        if let Some(timestamp) = stage.codex_version_synced_at {
            let mut db = super::archive::open_copy(&path).await?;
            let actual: i64 = sqlx::query_scalar("UPDATE codex_version_settings SET synced_at=? WHERE name='openai_codex_client_version_synced' AND synced_at IS NULL RETURNING synced_at")
                .bind(timestamp).fetch_one(&mut db).await?;
            ensure!(
                actual == timestamp,
                "Codex synced version timestamp mismatch"
            );
        }
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::CODEX_CLIENT_KEYS
                    .into_iter()
                    .map(str::to_owned),
                "codex_client_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::openai_scheduler_weight_keys()
                    .into_iter()
                    .map(str::to_owned),
                "openai_scheduler_weights",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::GROK_GATEWAY_KEYS
                    .into_iter()
                    .map(str::to_owned),
                "grok_gateway_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                std::iter::once(easyapi::Store::ACCOUNT_SCHEDULING_THRESHOLDS.to_owned()),
                "scheduling_threshold_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                std::iter::once(easyapi::Store::OPENCODE_GO_USAGE_SETTINGS.to_owned()),
                "opencode_go_usage_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                std::iter::once(easyapi::Store::OLLAMA_CLOUD_USAGE_SETTINGS.to_owned()),
                "ollama_cloud_usage_settings",
            )
            .await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::OPS_SETTING_KEYS
                    .into_iter()
                    .map(str::to_owned),
                "ops_settings",
            )
            .await?;
        stage.install_global_admin_key(&path, store).await?;
        stage.install_captcha_settings(&path, store).await?;
        stage.install_email_oauth_settings(&path, store).await?;
        stage.install_private_oidc_settings(&path, store).await?;
        stage.install_dingtalk_settings(&path, store).await?;
        stage.install_wechat_connect_settings(&path, store).await?;
        stage.install_smtp_settings(&path, store).await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::notification_template_keys(),
                "notification_email_templates",
            )
            .await?;
        for kind in super::notification_records::Records::ALL {
            stage.install_notification_records(&path, kind).await?;
        }
        stage.install_ticket_history(&path, store).await?;
        stage.install_provider_grants(&path).await?;
        stage.install_auth_source_settings(&path).await?;
        stage.install_registration_settings(&path).await?;
        stage
            .install_setting_rows(
                &path,
                easyapi::Store::affiliate_setting_names().map(String::from),
                "affiliate_reward_settings",
            )
            .await?;
        stage.install_forwarded_ip_settings(&path).await?;
        for (name, table) in super::security_settings::ROW_SETTINGS {
            stage
                .install_setting_rows(&path, std::iter::once(name.to_owned()), table)
                .await?;
        }
        stage.install_security_settings(&path, store, old).await?;
        stage.install_web_search(&path, store).await?;
        stage.install_promos(&path).await?;
        stage.install_scoped_keys(&path).await?;
        for table in [
            &super::promo::REDEEM_CODES,
            &super::affiliates::PROFILES,
            &super::affiliates::LEDGER,
            &super::affiliates::BACKFILLS,
            &super::audit_logs::AUDIT_LOGS,
            &super::tls_profiles::TABLE,
        ] {
            stage.install_counted_table(&path, table).await?;
        }
        let creation = stage.install_creation_defaults(&path).await?;
        stage.record_affiliate_rebate_import(&path).await?;
        let pending = stage.install_pending_subscriptions(&path).await?;
        let cards = stage.install_cards(&path).await?;
        let reset_keys = stage.install_reset_keys(&path).await?;
        use super::weekly_replays::Operation;
        let weekly_keys = stage.install_batch_keys(&path, Operation::Weekly).await?;
        let issue_keys = stage.install_batch_keys(&path, Operation::Issue).await?;
        let extend_keys = stage.install_batch_keys(&path, Operation::Extend).await?;
        let action_keys = stage
            .install_batch_keys(&path, Operation::BulkAction)
            .await?;
        let scoped_keys = stage.install_scoped_replays(&path).await?;
        ensure!(
            stage.spool.stream_position()? == stage.spool.metadata()?.len(),
            "migration spool has unread records"
        );
        easyapi::backup::verify_candidate(&path, &self.key())
            .context("exported candidate failed integrity, schema or key verification")?;
        file.sync_all()?;
        for sub in ["secrets", "data"] {
            fs::File::open(self.tmp.path().join(sub))?.sync_all()?;
        }
        if self.dest.is_some() {
            self.commit()?;
        } else {
            self.tmp
                .close()
                .context("cannot remove verified private candidate")?;
        }
        Ok((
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
            scoped_keys,
            action_keys,
        ))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn commit(self) -> Result<()> {
        easyapi::backup::publish_prepared_directory(
            self.tmp,
            self.dest
                .as_deref()
                .context("verification cannot publish")?,
        )
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn commit(self) -> Result<()> {
        anyhow::bail!("atomic candidate publishing requires Linux or macOS")
    }
}

pub(super) async fn seal(db: &mut SqliteConnection, report: &Report) -> Result<()> {
    let active: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE role='admin' AND status='active' AND deleted_at IS NULL)").fetch_one(&mut *db).await?;
    ensure!(
        active,
        "candidate requires an active imported administrator"
    );
    for (table, expected) in [
        ("users", i64::try_from(report.users)?),
        ("wallet_balances", i64::try_from(report.users)?),
        ("totp_factors", i64::try_from(report.totp_bound)?),
        ("auth_sessions", 0),
        ("totp_logins", 0),
        ("totp_setups", 0),
        ("groups", report.linked_rows["groups"]),
        (
            "user_allowed_groups",
            report.linked_rows["user_allowed_groups"],
        ),
        (
            "user_subscriptions",
            report.linked_rows["user_subscriptions"],
        ),
        ("personal_keys", report.linked_rows["api_keys"]),
    ] {
        let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&mut *db)
            .await
            .context("cannot reconcile candidate count")?;
        ensure!(total == expected, "candidate row count mismatch: {table}");
    }
    sqlx::query("INSERT INTO installation(singleton) VALUES(1)")
        .execute(db)
        .await
        .context("cannot seal installation")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn racing_empty_directory_is_not_replaced() {
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("candidate");
        let draft = Draft::new(Output::Publish(&dest)).unwrap();
        fs::create_dir(&dest).unwrap();
        assert!(draft.commit().is_err());
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn memory_projection_exports_a_real_standalone_file() {
        let root = tempfile::tempdir().unwrap();
        let key = root.path().join("key");
        let (_, pool) = easyapi::Store::candidate_projection(&key).await.unwrap();
        let file = root.path().join("copy.sqlite");
        sqlx::query("VACUUM INTO ?")
            .bind(file.to_str().unwrap())
            .execute(&pool)
            .await
            .unwrap();
        assert!(
            file.metadata().is_ok_and(|m| m.len() > 0),
            "vacuum did not write a file"
        );
        easyapi::backup::verify_candidate(&file, &key).unwrap();
    }

    #[tokio::test]
    async fn missing_or_unusable_administrators_do_not_seal_installation() {
        let (_, pool) = easyapi::Store::login_rehearsal().await.unwrap();
        let mut db = pool.acquire().await.unwrap();
        sqlx::query("INSERT INTO users(id,email,password_hash,role,status,deleted_at) VALUES('1','a@local.test','unused','admin','active','archived'),('2','b@local.test','unused','admin','disabled',NULL),('3','c@local.test','unused','user','active',NULL)").execute(&mut *db).await.unwrap();
        assert!(
            seal(&mut db, &Report::default())
                .await
                .unwrap_err()
                .to_string()
                .contains("active imported administrator")
        );
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM installation")
            .fetch_one(&mut *db)
            .await
            .unwrap();
        assert_eq!(n, 0);
    }
}
