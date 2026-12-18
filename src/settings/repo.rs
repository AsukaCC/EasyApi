use super::{AdminSettings, Changes, DEFAULT_GUIDE, Error, PublicResponse, PublicSettings};
use crate::{Store, auth::Subject};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct PublicRow {
    support_tickets_enabled: bool,
    support_ticket_account_enabled: bool,
    support_ticket_refund_enabled: bool,
    api_base_url: String,
    account_quota_notify_enabled: bool,
    passkey_enabled: Option<bool>,
    balance_low_notify_enabled: bool,
    balance_low_notify_threshold: String,
    balance_low_notify_recharge_url: String,
    subscription_enabled: Option<bool>,
    payment_enabled: Option<bool>,
    allow_user_view_error_requests: bool,
    totp_enabled: bool,
    site_name: String,
    site_subtitle: String,
    backend_mode_enabled: bool,
    usage_guide_enabled: bool,
}
impl PublicSettings {
    fn from_row(row: PublicRow, passkey_configured: bool) -> Self {
        Self {
            support_tickets_enabled: false,
            support_ticket_account_enabled: row.support_ticket_account_enabled,
            support_ticket_refund_enabled: row.support_ticket_refund_enabled,
            api_base_url: row.api_base_url,
            account_quota_notify_enabled: row.account_quota_notify_enabled,
            passkey_enabled: passkey_configured && row.passkey_enabled.unwrap_or(true),
            balance_low_notify_enabled: row.balance_low_notify_enabled,
            balance_low_notify_threshold: row
                .balance_low_notify_threshold
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or_default(),
            balance_low_notify_recharge_url: row.balance_low_notify_recharge_url,
            subscription_enabled: row.subscription_enabled,
            payment_enabled: row.payment_enabled,
            allow_user_view_error_requests: row.allow_user_view_error_requests,
            totp_enabled: row.totp_enabled,
            site_name: row.site_name,
            site_subtitle: row.site_subtitle,
            backend_mode_enabled: row.backend_mode_enabled,
            usage_guide_enabled: false,
        }
    }
}
#[derive(sqlx::FromRow)]
struct PublicOidcRow {
    #[sqlx(flatten)]
    common: PublicRow,
    oidc_connect_enabled: Option<bool>,
    oidc_connect_provider_name: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SettingsRow {
    openai_oauth_scheduling_rate_multiplier: Option<String>,
    openai_low_upstream_rate_priority_enabled: Option<String>,
    openai_advanced_scheduler_sticky_weighted_enabled: Option<String>,
    openai_advanced_scheduler_lb_top_k: Option<String>,
    openai_advanced_scheduler_enabled: Option<String>,
    openai_advanced_scheduler_subscription_priority_enabled: Option<String>,
    openai_fast_policy_settings: Option<String>,
    openai_ttft_mode: Option<String>,
    support_tickets_user_visible: bool,
    subscription_expiry_notify_enabled: Option<bool>,
    account_quota_notify_emails: String,
    frontend_url: String,
    payment_user_visible: Option<bool>,
    allow_ungrouped_key_scheduling: bool,
    step_up_enabled: bool,
    #[sqlx(flatten)]
    public: PublicRow,
    usage_guide_content_md: Option<String>,
}
pub(crate) async fn read_semantic_ttft(store: &Store) -> Result<bool, sqlx::Error> {
    let mode: Option<String> =
        sqlx::query_scalar("SELECT openai_ttft_mode FROM panel_settings WHERE singleton=1")
            .fetch_one(&store.0)
            .await?;
    Ok(semantic_ttft(mode.as_deref()))
}

pub(crate) fn semantic_ttft(mode: Option<&str>) -> bool {
    mode.is_some_and(|s| s.trim().eq_ignore_ascii_case("semantic"))
}

async fn settings_row(conn: &mut SqliteConnection, store: &Store) -> Result<AdminSettings, Error> {
    let deployment = store.5.as_deref();
    let row: SettingsRow = sqlx::query_as("SELECT p.*,(SELECT enabled FROM subscription_read_policy) subscription_enabled,f.admin_enabled AS payment_enabled,f.public_enabled AS payment_user_visible FROM panel_settings p LEFT JOIN payment_feature_flags f ON true WHERE p.singleton=1")
        .fetch_one(&mut *conn)
        .await?;
    let affiliate = super::registration::affiliate(conn).await?;
    let policy = &store.8.openai_gateway;
    Ok(AdminSettings {
        openai_gateway_policy: serde_json::json!({
            "strategy": policy.strategy, "affinity":policy.affinity,
            "session_seconds":store.8.session_ttl().as_secs(), "response_seconds":store.8.response_id_ttl().as_secs(),
            "key_rpm":policy.key_rpm, "key_concurrency":policy.key_concurrency,
            "same_account_retries":policy.same_account_retries,"max_rotations":policy.max_rotations,
            "timezone":policy.timezone.name(),"shift_count":policy.shifts.len(),
            "weights":policy.weights,"reset_windows":policy.reset_windows,
            "tolerance_minutes":policy.tolerance_minutes, "diagnostics":policy.diagnostics,
            "keep_off_shift_sessions":policy.keep_off_shift_sessions, "max_retry_after_seconds":policy.max_retry_after_seconds
        }),
        web_search_emulation_enabled: super::web_search::active(conn).await?,
        payment_fields: crate::user_directory::payment_edit::panel(conn)
            .await
            .map_err(Error::Directory)?,
        risk_control_enabled: super::risk_control::enabled(conn).await?,
        monitor: super::channel_monitor::read(conn).await?,
        channels: super::available_channels::read(conn).await?,
        plaza: super::model_plaza::read(conn).await?,
        agreement: super::login_agreement::read(conn).await?,
        platform: super::platform::read(conn, true).await?,
        ops: super::ops::Panel::read(conn).await?,
        account_scheduling_thresholds: super::scheduling_thresholds::read(conn).await?,
        codex_versions: super::codex_versions::read(conn).await?,
        codex_restrictions: super::codex_restrictions::read(conn).await?,
        openai_oauth_scheduling_rate_multiplier: super::oauth_scheduling_rate(
            row.openai_oauth_scheduling_rate_multiplier.as_deref(),
        ),
        openai_low_upstream_rate_priority_enabled: row
            .openai_low_upstream_rate_priority_enabled
            .as_deref()
            == Some("true"),
        scheduler_weights: super::scheduler_weights::panel(
            conn,
            store.8.openai_ws.scheduler_score_weights,
        )
        .await?,
        openai_advanced_scheduler_sticky_weighted_enabled: row
            .openai_advanced_scheduler_sticky_weighted_enabled
            .as_deref()
            == Some("true"),
        openai_advanced_scheduler_lb_top_k: row
            .openai_advanced_scheduler_lb_top_k
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_owned(),
        openai_advanced_scheduler_effective_lb_top_k: store.8.openai_ws.lb_top_k.to_string(),
        openai_advanced_scheduler_enabled: row.openai_advanced_scheduler_enabled.as_deref()
            == Some("true"),
        openai_advanced_scheduler_subscription_priority_enabled: row
            .openai_advanced_scheduler_subscription_priority_enabled
            .as_deref()
            == Some("true"),
        openai_fast_policy_settings: super::fast_policy::Policy::stored(
            row.openai_fast_policy_settings.as_deref(),
        ),
        openai_ttft_mode: if semantic_ttft(row.openai_ttft_mode.as_deref()) {
            "semantic"
        } else {
            "visible"
        },
        model_fallback: super::model_fallback::read(conn).await?,
        claude_versions: super::claude_versions::read(conn).await?,
        enable_anthropic_cache_ttl_1h_injection: sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM anthropic_gateway_settings WHERE name=? AND value='true')",
        )
        .bind(Store::ANTHROPIC_CACHE_TTL_SETTING)
        .fetch_one(&mut *conn)
        .await?,
        dingtalk: super::dingtalk::read(store, conn).await?,
        oidc: super::oidc::read(store, conn).await?,
        wechat: super::wechat_connect::read(store, conn, true).await?,
        support_tickets_user_visible: row.public.support_tickets_enabled
            && row.support_tickets_user_visible,
        subscription_expiry_notify_enabled: row.subscription_expiry_notify_enabled.unwrap_or(true),
        account_quota_notify_emails: serde_json::from_str(&row.account_quota_notify_emails)
            .map_err(|_| Error::Unavailable)?,
        email_oauth: super::email_oauth::read(conn, true).await?,
        default_platform_quotas: super::signup_quotas::global(conn).await?,
        user_limits: super::registration::user_limits(conn).await?,
        creation_policy: super::creation_policy::read(conn).await?,
        smtp: super::smtp::read(conn).await?,
        rewards: super::rewards::read(conn).await?,
        audit_log_retention_days: crate::audit::retention::days(conn).await?,
        forwarded_ip: super::forwarded_ip::read(conn).await?,
        bonus_balance_default_validity_days: super::bonus_validity_days(conn).await?,
        registration: super::registration::read(conn, affiliate.affiliate_user_visible).await?,
        affiliate,
        auth_sources: super::auth_sources::admin_fields(conn).await?,
        captcha: store.admin_captcha_settings(conn).await?,
        totp_encryption_key_configured: store.1.totp_encryption_key_configured(),
        passkey_configured: deployment.is_some(),
        passkey_rp_id: deployment.map(|d| d.rp_id.clone()).unwrap_or_default(),
        passkey_rp_origins: deployment.map(|d| d.origins.clone()).unwrap_or_default(),
        frontend_url: row.frontend_url,
        payment_user_visible: row.payment_user_visible,
        allow_ungrouped_key_scheduling: row.allow_ungrouped_key_scheduling,
        session_binding_enabled: Store::network_binding_enabled(conn).await?,
        step_up_enabled: row.step_up_enabled,
        public: PublicSettings::from_row(row.public, deployment.is_some()),
        usage_guide_content_md: row
            .usage_guide_content_md
            .unwrap_or_else(|| DEFAULT_GUIDE.into()),
    })
}

impl Store {
    pub(crate) async fn stored_frontend_url(&self) -> Result<String, sqlx::Error> {
        sqlx::query_scalar("SELECT frontend_url FROM panel_settings WHERE singleton=1")
            .fetch_one(&self.0)
            .await
    }
    pub(super) async fn public_settings(&self) -> Result<PublicResponse, Error> {
        // This projection does not read the draft body (up to 1 MiB) or any secret settings.
        let row:PublicOidcRow=sqlx::query_as("SELECT (support_tickets_enabled AND support_tickets_user_visible) AS support_tickets_enabled,support_ticket_account_enabled,support_ticket_refund_enabled,
            (SELECT enabled FROM subscription_read_policy) subscription_enabled,(SELECT public_enabled FROM payment_feature_flags) payment_enabled,api_base_url,site_name,site_subtitle,backend_mode_enabled,usage_guide_enabled,totp_enabled,passkey_enabled,allow_user_view_error_requests,balance_low_notify_enabled,balance_low_notify_threshold,balance_low_notify_recharge_url,account_quota_notify_enabled,oidc_connect_enabled,oidc_connect_provider_name FROM panel_settings WHERE singleton=1").fetch_one(&self.0).await?;
        let enabled = row.oidc_connect_enabled.unwrap_or_else(|| {
            std::env::var("OIDC_CONNECT_ENABLED")
                .is_ok_and(|v| matches!(v.as_str(), "1" | "t" | "T" | "true" | "TRUE" | "True"))
        });
        let name = row
            .oidc_connect_provider_name
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("OIDC_CONNECT_PROVIDER_NAME")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| "OIDC".to_owned());
        let mut tx = self.0.begin().await?;
        let affiliate = super::registration::affiliate(&mut tx).await?;
        let registration =
            super::registration::read(&mut tx, affiliate.affiliate_user_visible).await?;
        let email_oauth = super::email_oauth::read(&mut tx, false).await?;
        let dingtalk_oauth_enabled = super::dingtalk::public_enabled(self, &mut tx).await?;
        let wechat = super::wechat_connect::read(self, &mut tx, false).await?;
        let platform = super::platform::read(&mut tx, false).await?;
        let agreement = super::login_agreement::read(&mut tx).await?;
        let mut monitor = super::channel_monitor::read(&mut tx).await?.public();
        monitor.channel_monitor_enabled = false;
        let plaza = super::model_plaza::read(&mut tx).await?;
        let risk_control_enabled = super::risk_control::enabled(&mut tx).await?;
        tx.commit().await?;
        Ok(PublicResponse {
            risk_control_enabled,
            monitor,
            available_channels_enabled: false,
            model_plaza_enabled: false,
            model_plaza_require_auth: plaza.model_plaza_require_auth,
            login_agreement_revision: agreement.revision()?,
            agreement,
            platform,
            wechat,
            email_oauth,
            registration,
            affiliate_enabled: false,
            force_email_on_third_party_signup:sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM auth_source_default_settings WHERE name='force_email_on_third_party_signup' AND value='true')").fetch_one(&self.0).await?,
            captcha: super::captcha::Public::read(&mut *self.0.acquire().await?).await?,
            common: PublicSettings::from_row(row.common, self.5.is_some()),
            dingtalk_oauth_enabled,
            oidc_oauth_enabled: enabled,
            oidc_oauth_provider_name: name.trim().to_owned(),
        })
    }
    pub(super) async fn admin_settings(&self) -> Result<AdminSettings, Error> {
        let mut tx = self.0.begin().await?;
        let mut cfg = settings_row(&mut tx, self).await?;
        tx.commit().await?;
        cfg.ops.ops_monitoring_enabled &= self.8.ops.enabled.unwrap_or(true);
        Ok(cfg)
    }
    pub(super) async fn update_settings(
        &self,
        who: &Subject,
        changes: &Changes,
    ) -> Result<AdminSettings, Error> {
        let captcha = self.prepare_captcha_patch(&changes.captcha).await?;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let (bound, grant) = if let Some(tag) = &who.global_key {
            if Store::global_admin_owner(&mut tx, tag)
                .await
                .map_err(|_| Error::Revoked)?
                != who.id
            {
                return Err(Error::Revoked);
            }
            (false, false)
        } else {
            sqlx::query_as::<_,(bool,bool)>("SELECT u.totp_enabled,s.step_up_until>unixepoch() FROM auth_sessions s JOIN users u ON u.id=s.user_id AND u.token_version=s.token_version AND u.totp_enabled=s.mfa_verified WHERE s.sid=? AND u.id=? AND s.refresh_expires>unixepoch() AND u.status='active' AND u.deleted_at IS NULL AND u.role='admin'").bind(&who.sid).bind(&who.id).fetch_optional(&mut *tx).await?.ok_or(Error::Revoked)?
        };
        let before = settings_row(&mut tx, self).await?;
        if changes.totp_enabled == Some(true)
            && !before.public.totp_enabled
            && !before.totp_encryption_key_configured
        {
            return Err(Error::TotpKeyRequired);
        }
        let mut fields = Vec::new();
        if !changes.payment.panel_fields.is_empty() {
            crate::user_directory::payment_edit::save(&mut tx, &changes.payment, None)
                .await
                .map_err(Error::Directory)?;
            let current = crate::user_directory::payment_edit::panel(&mut tx)
                .await
                .map_err(Error::Directory)?;
            for &field in &changes.payment.panel_fields {
                if before.payment_fields.get(field) != current.get(field) {
                    fields.push(field);
                }
            }
        }
        let enabled = changes
            .support_tickets_enabled
            .unwrap_or(before.public.support_tickets_enabled);
        let visible = changes
            .support_tickets_user_visible
            .unwrap_or(before.support_tickets_user_visible);
        let account = changes
            .support_ticket_account_enabled
            .unwrap_or(before.public.support_ticket_account_enabled);
        let refund = changes
            .support_ticket_refund_enabled
            .unwrap_or(before.public.support_ticket_refund_enabled);
        for (field, changed) in [
            (
                "support_tickets_enabled",
                enabled != before.public.support_tickets_enabled,
            ),
            (
                "support_tickets_user_visible",
                visible != before.support_tickets_user_visible,
            ),
            (
                "support_ticket_account_enabled",
                account != before.public.support_ticket_account_enabled,
            ),
            (
                "support_ticket_refund_enabled",
                refund != before.public.support_ticket_refund_enabled,
            ),
        ] {
            if changed {
                fields.push(field);
            }
        }
        if !fields.is_empty() {
            sqlx::query("UPDATE panel_settings SET support_tickets_enabled=?,support_tickets_user_visible=?,support_ticket_account_enabled=?,support_ticket_refund_enabled=? WHERE singleton=1")
                .bind(enabled).bind(visible).bind(account).bind(refund).execute(&mut *tx).await?;
        }
        if changes.payment_enabled.is_some() || changes.payment_user_visible.is_some() {
            let previous_enabled = before.public.payment_enabled.ok_or(Error::Unavailable)?;
            let previous_visible = before.payment_user_visible.ok_or(Error::Unavailable)?;
            let enabled = changes.payment_enabled.unwrap_or(previous_enabled);
            if !enabled && changes.payment_user_visible == Some(true) {
                return Err(Error::Visibility);
            }
            let visible = enabled && changes.payment_user_visible.unwrap_or(previous_visible);
            sqlx::query(
                "INSERT INTO payment_feature_settings(scope,enabled,visible,preferred_visible)
                VALUES((SELECT scope FROM payment_feature_flags),?,?,?)
                ON CONFLICT(scope) DO UPDATE SET enabled=excluded.enabled,visible=excluded.visible,preferred_visible=excluded.preferred_visible",
            )
            .bind(enabled)
            .bind(visible)
            .bind(visible)
            .execute(&mut *tx)
            .await?;
            if enabled != previous_enabled {
                fields.push("payment_enabled");
            }
            if visible != previous_visible {
                fields.push("payment_user_visible");
            }
        }
        if let Some(url) = &changes.api_base_url
            && url != &before.public.api_base_url
        {
            sqlx::query("UPDATE panel_settings SET api_base_url=? WHERE singleton=1")
                .bind(url)
                .execute(&mut *tx)
                .await?;
            fields.push("api_base_url");
        }
        if let Some(enabled) = changes.subscription_expiry_notify_enabled {
            sqlx::query(
                "UPDATE panel_settings SET subscription_expiry_notify_enabled=? WHERE singleton=1",
            )
            .bind(enabled)
            .execute(&mut *tx)
            .await?;
            if enabled != before.subscription_expiry_notify_enabled {
                fields.push("subscription_expiry_notify_enabled");
            }
        }
        if let Some(enabled) = changes.enable_anthropic_cache_ttl_1h_injection {
            sqlx::query("INSERT INTO anthropic_gateway_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
                .bind(Store::ANTHROPIC_CACHE_TTL_SETTING).bind(enabled.to_string()).execute(&mut *tx).await?;
            if enabled != before.enable_anthropic_cache_ttl_1h_injection {
                fields.push(Store::ANTHROPIC_CACHE_TTL_SETTING);
            }
        }
        fields
            .extend(super::creation_policy::save(&mut tx, &before.creation_policy, changes).await?);
        fields.extend(before.ops.save(&mut tx, changes).await?);
        if let Some(limits) = &changes.account_scheduling_thresholds
            && super::scheduling_thresholds::save(
                &mut tx,
                limits,
                &before.account_scheduling_thresholds,
            )
            .await?
        {
            fields.push(Store::ACCOUNT_SCHEDULING_THRESHOLDS);
        }
        fields.extend(
            super::codex_restrictions::save(&mut tx, &before.codex_restrictions, changes).await?,
        );
        fields.extend(super::codex_versions::save(&mut tx, &before.codex_versions, changes).await?);
        fields.extend(
            super::scheduler_weights::save(
                &mut tx,
                self.8.openai_ws.scheduler_score_weights,
                &before.scheduler_weights,
                &changes.scheduler_weights,
            )
            .await?,
        );
        if let Some(raw) = &changes.openai_advanced_scheduler_lb_top_k {
            let raw = raw.trim();
            let value = if raw.is_empty() {
                String::new()
            } else {
                raw.parse::<isize>()
                    .ok()
                    .filter(|v| *v > 0)
                    .ok_or(Error::InvalidTopK)?
                    .to_string()
            };
            sqlx::query(
                "UPDATE panel_settings SET openai_advanced_scheduler_lb_top_k=? WHERE singleton=1",
            )
            .bind(&value)
            .execute(&mut *tx)
            .await?;
            if before.openai_advanced_scheduler_lb_top_k != value {
                fields.push("openai_advanced_scheduler_lb_top_k");
            }
        }
        if let Some(submitted) = &changes.openai_oauth_scheduling_rate_multiplier {
            let rate = submitted
                .as_ref()
                .map(|n| {
                    super::oauth_scheduling_rate(Some(n.as_str()))
                        .ok_or(Error::InvalidOauthSchedulingRate)
                })
                .transpose()?;
            let raw = rate.as_ref().map_or("", serde_json::Number::as_str);
            sqlx::query("UPDATE panel_settings SET openai_oauth_scheduling_rate_multiplier=? WHERE singleton=1")
                .bind(raw).execute(&mut *tx).await?;
            if before.openai_oauth_scheduling_rate_multiplier != rate {
                fields.push("openai_oauth_scheduling_rate_multiplier");
            }
        }
        for (column, submitted, previous) in [
            (
                "openai_low_upstream_rate_priority_enabled",
                changes.openai_low_upstream_rate_priority_enabled,
                before.openai_low_upstream_rate_priority_enabled,
            ),
            (
                "openai_advanced_scheduler_enabled",
                changes.openai_advanced_scheduler_enabled,
                before.openai_advanced_scheduler_enabled,
            ),
            (
                "openai_advanced_scheduler_sticky_weighted_enabled",
                changes.openai_advanced_scheduler_sticky_weighted_enabled,
                before.openai_advanced_scheduler_sticky_weighted_enabled,
            ),
            (
                "openai_advanced_scheduler_subscription_priority_enabled",
                changes.openai_advanced_scheduler_subscription_priority_enabled,
                before.openai_advanced_scheduler_subscription_priority_enabled,
            ),
        ] {
            if let Some(enabled) = submitted {
                sqlx::query(&format!(
                    "UPDATE panel_settings SET {column}=? WHERE singleton=1"
                ))
                .bind(enabled.to_string())
                .execute(&mut *tx)
                .await?;
                if previous != enabled {
                    fields.push(column);
                }
            }
        }
        if let Some(policy) = &changes.openai_fast_policy_settings {
            policy.save(&mut tx).await?;
            if *policy != before.openai_fast_policy_settings {
                fields.push(super::fast_policy::KEY);
            }
        }
        if let Some(mode) = &changes.openai_ttft_mode {
            let mode = match mode.trim().to_ascii_lowercase().as_str() {
                "" | "visible" => "visible",
                "semantic" => "semantic",
                _ => return Err(Error::InvalidTtftMode),
            };
            sqlx::query("UPDATE panel_settings SET openai_ttft_mode=? WHERE singleton=1")
                .bind(mode)
                .execute(&mut *tx)
                .await?;
            if before.openai_ttft_mode != mode {
                fields.push("openai_ttft_mode");
            }
        }
        if let Some(enabled) = changes.risk_control_enabled
            && enabled != before.risk_control_enabled
        {
            sqlx::query("UPDATE panel_settings SET risk_control_enabled=? WHERE singleton=1")
                .bind(enabled)
                .execute(&mut *tx)
                .await?;
            fields.push("risk_control_enabled");
        }
        fields.extend(super::channel_monitor::save(&mut tx, &before.monitor, changes).await?);
        fields.extend(super::available_channels::save(&mut tx, &before.channels, changes).await?);
        fields.extend(super::model_plaza::save(&mut tx, &before.plaza, changes).await?);
        fields.extend(super::login_agreement::save(&mut tx, &before.agreement, changes).await?);
        fields.extend(super::platform::save(&mut tx, &before.platform, &changes.platform).await?);
        fields.extend(super::model_fallback::save(&mut tx, &before.model_fallback, changes).await?);
        fields
            .extend(super::claude_versions::save(&mut tx, &before.claude_versions, changes).await?);
        if let Some(enabled) = changes.account_quota_notify_enabled
            && enabled != before.public.account_quota_notify_enabled
        {
            sqlx::query(
                "UPDATE panel_settings SET account_quota_notify_enabled=? WHERE singleton=1",
            )
            .bind(enabled)
            .execute(&mut *tx)
            .await?;
            fields.push("account_quota_notify_enabled");
        }
        if let Some(emails) = &changes.account_quota_notify_emails
            && emails != &before.account_quota_notify_emails
        {
            sqlx::query(
                "UPDATE panel_settings SET account_quota_notify_emails=? WHERE singleton=1",
            )
            .bind(serde_json::to_string(emails).map_err(|_| Error::Unavailable)?)
            .execute(&mut *tx)
            .await?;
            fields.push("account_quota_notify_emails");
        }
        fields.extend(super::email_oauth::save(self, &mut tx, &changes.email_oauth).await?);
        fields.extend(super::dingtalk::save(self, &mut tx, &changes.dingtalk).await?);
        fields.extend(super::oidc::save(self, &mut tx, changes.oidc.clone()).await?);
        fields.extend(super::wechat_connect::save(self, &mut tx, &changes.wechat).await?);
        fields.extend(super::smtp::save(self, &mut tx, changes, &before.smtp).await?);
        fields.extend(super::rewards::save(&mut tx, changes, &before.rewards).await?);
        if let Some(days) = changes.audit_log_retention_days {
            crate::audit::retention::save_days(&mut tx, days).await?;
            if before.audit_log_retention_days != days.max(0) {
                fields.push(Store::AUDIT_RETENTION_SETTING);
            }
        }
        fields.extend(super::forwarded_ip::save(&mut tx, &before.forwarded_ip, changes).await?);
        fields.extend(super::registration::save(&mut tx, &before.affiliate, changes).await?);
        if let Some(captcha) = captcha {
            fields.extend(self.save_captcha_patch(&mut tx, captcha).await?);
        }
        fields.extend(
            super::auth_sources::save(&mut tx, &changes.auth_sources, &before.auth_sources).await?,
        );
        if let Some(enabled) = changes.passkey_enabled {
            if enabled && !before.passkey_configured {
                return Err(Error::PasskeyConfig);
            }
            sqlx::query("UPDATE panel_settings SET passkey_enabled=? WHERE singleton=1")
                .bind(enabled)
                .execute(&mut *tx)
                .await?;
            if enabled != before.public.passkey_enabled {
                fields.push("passkey_enabled");
            }
        }
        if changes
            .balance_low_notify_enabled
            .is_some_and(|v| v != before.public.balance_low_notify_enabled)
        {
            fields.push("balance_low_notify_enabled");
        }
        if changes
            .balance_low_notify_threshold
            .is_some_and(|v| v != before.public.balance_low_notify_threshold)
        {
            fields.push("balance_low_notify_threshold");
        }
        if changes
            .balance_low_notify_recharge_url
            .as_ref()
            .is_some_and(|v| v != &before.public.balance_low_notify_recharge_url)
        {
            fields.push("balance_low_notify_recharge_url");
        }
        if let Some(url) = &changes.frontend_url
            && url != &before.frontend_url
        {
            sqlx::query("UPDATE panel_settings SET frontend_url=? WHERE singleton=1")
                .bind(url)
                .execute(&mut *tx)
                .await?;
            fields.push("frontend_url");
        }
        if let Some(enabled) = changes.allow_user_view_error_requests
            && enabled != before.public.allow_user_view_error_requests
        {
            sqlx::query(
                "UPDATE panel_settings SET allow_user_view_error_requests=? WHERE singleton=1",
            )
            .bind(enabled)
            .execute(&mut *tx)
            .await?;
            fields.push("allow_user_view_error_requests");
        }
        if let Some(enabled) = changes.allow_ungrouped_key_scheduling
            && enabled != before.allow_ungrouped_key_scheduling
        {
            sqlx::query(
                "UPDATE panel_settings SET allow_ungrouped_key_scheduling=? WHERE singleton=1",
            )
            .bind(enabled)
            .execute(&mut *tx)
            .await?;
            fields.push("allow_ungrouped_key_scheduling");
        }
        if changes
            .totp_enabled
            .is_some_and(|b| b != before.public.totp_enabled)
        {
            fields.push("totp_enabled");
        }
        if let Some(enabled) = changes.session_binding_enabled
            && enabled != before.session_binding_enabled
        {
            sqlx::query("INSERT INTO session_security_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
                .bind(Store::SESSION_BINDING_SETTING).bind(enabled.to_string()).execute(&mut *tx).await?;
            fields.push(Store::SESSION_BINDING_SETTING);
        }
        if let Some(enable) = changes.step_up_enabled
            && enable != before.step_up_enabled
        {
            if who.global_key.is_some() {
                return Err(Error::MachineStepUp);
            }
            match (enable, bound, grant) {
                (true, false, _) => return Err(Error::StepUpEnroll),
                (false, false, _) => return Err(Error::StepUpMissing),
                (false, true, false) => return Err(Error::StepUpRequired),
                _ => fields.push("step_up_enabled"),
            }
        }
        if changes
            .site_name
            .as_ref()
            .is_some_and(|s| s != &before.public.site_name)
        {
            fields.push("site_name");
        }
        if changes
            .site_subtitle
            .as_ref()
            .is_some_and(|s| s != &before.public.site_subtitle)
        {
            fields.push("site_subtitle");
        }
        if changes
            .backend_mode_enabled
            .is_some_and(|b| b != before.public.backend_mode_enabled)
        {
            fields.push("backend_mode_enabled");
        }
        if changes
            .usage_guide_enabled
            .is_some_and(|b| b != before.public.usage_guide_enabled)
        {
            fields.push("usage_guide_enabled");
        }
        if changes
            .usage_guide_content_md
            .as_ref()
            .is_some_and(|s| s != &before.usage_guide_content_md)
        {
            fields.push("usage_guide_content_md");
        }
        if !fields.is_empty() {
            sqlx::query("UPDATE panel_settings SET balance_low_notify_enabled=coalesce(?,balance_low_notify_enabled),balance_low_notify_threshold=coalesce(?,balance_low_notify_threshold),balance_low_notify_recharge_url=coalesce(?,balance_low_notify_recharge_url) WHERE singleton=1")
                .bind(changes.balance_low_notify_enabled)
                .bind(changes.balance_low_notify_threshold.map(|v| format!("{v:.8}")))
                .bind(&changes.balance_low_notify_recharge_url)
                .execute(&mut *tx).await?;
            if fields.contains(&"totp_enabled") || fields.contains(&"step_up_enabled") {
                sqlx::query("UPDATE panel_settings SET totp_enabled=coalesce(?,totp_enabled),step_up_enabled=coalesce(?,step_up_enabled) WHERE singleton=1").bind(changes.totp_enabled).bind(changes.step_up_enabled).execute(&mut *tx).await?;
                if changes.totp_enabled == Some(false) {
                    sqlx::query("DELETE FROM totp_setups")
                        .execute(&mut *tx)
                        .await?;
                }
            }
            sqlx::query("UPDATE panel_settings SET site_name=coalesce(?,site_name),site_subtitle=coalesce(?,site_subtitle),backend_mode_enabled=coalesce(?,backend_mode_enabled), usage_guide_enabled=coalesce(?,usage_guide_enabled), guide_updated_at=CASE WHEN ? THEN strftime('%Y-%m-%dT%H:%M:%SZ','now') ELSE guide_updated_at END, usage_guide_content_md=coalesce(?,usage_guide_content_md) WHERE singleton=1")
            .bind(&changes.site_name).bind(&changes.site_subtitle).bind(changes.backend_mode_enabled).bind(changes.usage_guide_enabled).bind(fields.contains(&"usage_guide_content_md")).bind(&changes.usage_guide_content_md).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO settings_changes(actor_user_id,changed_fields) VALUES(?,?)")
                .bind(&who.id)
                .bind(serde_json::to_string(&fields).map_err(|_| Error::Unavailable)?)
                .execute(&mut *tx)
                .await?;
        }
        let result = settings_row(&mut tx, self).await?;
        super::dingtalk::ensure_attributes(&mut tx, &result.dingtalk).await;
        tx.commit().await?;
        if fields.contains(&"channel_monitor_enabled") {
            self.13.notify_one();
        }
        Ok(result)
    }
    pub(super) async fn read_guide(&self, role: &str) -> Result<(String, String), Error> {
        let (backend,enabled,content,updated):(bool,bool,Option<String>,Option<String>)=sqlx::query_as("SELECT backend_mode_enabled,usage_guide_enabled,CASE WHEN usage_guide_enabled THEN usage_guide_content_md END,guide_updated_at FROM panel_settings WHERE singleton=1").fetch_one(&self.0).await?;
        if backend && role != "admin" {
            return Err(Error::BackendOnly);
        }
        if !enabled {
            return Err(if role == "admin" {
                Error::GuideMissing
            } else {
                Error::FeatureDisabled
            });
        }
        Ok((
            content.unwrap_or_else(|| DEFAULT_GUIDE.into()),
            updated.unwrap_or_default(),
        ))
    }
}
