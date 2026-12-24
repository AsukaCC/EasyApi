use super::{AdminSettings, Changes, Error, PublicResponse, PublicSettings};
use crate::{Store, auth::Subject};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct PublicRow {
    api_base_url: String,
    account_quota_notify_enabled: bool,
    passkey_enabled: Option<bool>,
    balance_low_notify_enabled: bool,
    balance_low_notify_threshold: String,
    balance_low_notify_recharge_url: String,
    allow_user_view_error_requests: bool,
    totp_enabled: bool,
    site_name: String,
    site_subtitle: String,
    backend_mode_enabled: bool,
}
impl PublicSettings {
    async fn from_row(
        db: &mut SqliteConnection,
        row: PublicRow,
        passkey_configured: bool,
    ) -> Result<Self, Error> {
        let tickets = crate::user_directory::tickets_ready(db).await?;
        let payment = crate::user_directory::payment_configured(db)
            .await
            .map_err(Error::Directory)?;
        Ok(Self {
            support_tickets_enabled: tickets,
            support_ticket_account_enabled: tickets,
            support_ticket_refund_enabled: tickets && payment,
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
            payment_enabled: Some(payment),
            allow_user_view_error_requests: row.allow_user_view_error_requests,
            totp_enabled: row.totp_enabled,
            site_name: row.site_name,
            site_subtitle: row.site_subtitle,
            backend_mode_enabled: row.backend_mode_enabled,
        })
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
    openai_fast_policy_settings: Option<String>,
    openai_ttft_mode: Option<String>,
    account_quota_notify_emails: String,
    frontend_url: String,
    allow_ungrouped_key_scheduling: bool,
    step_up_enabled: bool,
    #[sqlx(flatten)]
    public: PublicRow,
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
    let row: SettingsRow = sqlx::query_as("SELECT * FROM panel_settings WHERE singleton=1")
        .fetch_one(&mut *conn)
        .await?;
    let public = PublicSettings::from_row(conn, row.public, deployment.is_some()).await?;
    let affiliate = super::registration::affiliate(conn).await?;
    let policy = &store.gateway_policy();
    Ok(AdminSettings {
        openai_gateway_policy: serde_json::json!({
            "strategy": policy.strategy, "affinity":policy.affinity,
            "session_seconds":store.gateway_session_ttl().as_secs(), "response_seconds":store.8.response_id_ttl().as_secs(),
            "key_rpm":policy.key_rpm, "key_concurrency":policy.key_concurrency,
            "same_account_retries":policy.same_account_retries,"max_rotations":policy.max_rotations,
            "timezone":policy.timezone.name(),"shift_count":policy.shifts.len(),
            "weights":policy.weights,"reset_windows":policy.reset_windows,
            "tolerance_minutes":policy.tolerance_minutes, "diagnostics":policy.diagnostics,
            "keep_off_shift_sessions":policy.keep_off_shift_sessions, "max_retry_after_seconds":policy.max_retry_after_seconds
        }),
        payment_fields: crate::user_directory::payment_edit::panel(conn)
            .await
            .map_err(Error::Directory)?,
        risk_control_enabled: super::risk_control::enabled(conn).await?,
        monitor: super::channel_monitor::read(conn).await?,
        channels: super::available_channels::read(conn).await?,
        platform: super::platform::read(conn, true).await?,
        ops: {
            let mut panel = super::ops::Panel::read(conn).await?;
            panel.ops_monitoring_enabled = store.8.ops.enabled.unwrap_or(true);
            panel
        },
        account_scheduling_thresholds: super::scheduling_thresholds::read(conn).await?,
        codex_versions: super::codex_versions::read(conn).await?,
        codex_restrictions: super::codex_restrictions::read(conn).await?,
        openai_fast_policy_settings: super::fast_policy::Policy::stored(
            row.openai_fast_policy_settings.as_deref(),
        ),
        openai_ttft_mode: if semantic_ttft(row.openai_ttft_mode.as_deref()) {
            "semantic"
        } else {
            "visible"
        },
        dingtalk: super::dingtalk::read(store, conn).await?,
        oidc: super::oidc::read(store, conn).await?,
        wechat: super::wechat_connect::read(store, conn, true).await?,
        support_tickets_user_visible: public.support_tickets_enabled,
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
        payment_user_visible: public.payment_enabled,
        allow_ungrouped_key_scheduling: row.allow_ungrouped_key_scheduling,
        session_binding_enabled: Store::network_binding_enabled(conn).await?,
        step_up_enabled: row.step_up_enabled,
        public,
    })
}

impl Store {
    pub(crate) async fn stored_frontend_url(&self) -> Result<String, sqlx::Error> {
        sqlx::query_scalar("SELECT frontend_url FROM panel_settings WHERE singleton=1")
            .fetch_one(&self.0)
            .await
    }
    pub(super) async fn public_settings(&self, mcp_enabled: bool) -> Result<PublicResponse, Error> {
        let mut tx = self.0.begin().await?;
        let row: PublicOidcRow = sqlx::query_as("SELECT * FROM panel_settings WHERE singleton=1")
            .fetch_one(&mut *tx)
            .await?;
        let common = PublicSettings::from_row(&mut tx, row.common, self.5.is_some()).await?;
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
        let affiliate = super::registration::affiliate(&mut tx).await?;
        let registration =
            super::registration::read(&mut tx, affiliate.affiliate_user_visible).await?;
        let email_oauth = super::email_oauth::read(&mut tx, false).await?;
        let dingtalk_oauth_enabled = super::dingtalk::public_enabled(self, &mut tx).await?;
        let wechat = super::wechat_connect::read(self, &mut tx, false).await?;
        let platform = super::platform::read(&mut tx, false).await?;
        let mut monitor = super::channel_monitor::read(&mut tx).await?.public();
        monitor.channel_monitor_enabled = false;
        let channels = super::available_channels::read(&mut tx).await?;
        let risk_control_enabled = super::risk_control::enabled(&mut tx).await?;
        tx.commit().await?;
        Ok(PublicResponse {
            risk_control_enabled,
            monitor,
            mcp_enabled,
            available_channels_enabled: channels.available_channels_user_visible,
            platform,
            wechat,
            email_oauth,
            registration,
            affiliate_enabled: affiliate.affiliate_user_visible,
            force_email_on_third_party_signup:sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM auth_source_default_settings WHERE name='force_email_on_third_party_signup' AND value='true')").fetch_one(&self.0).await?,
            captcha: super::captcha::Public::read(&mut *self.0.acquire().await?).await?,
            common,
            dingtalk_oauth_enabled,
            oidc_oauth_enabled: enabled,
            oidc_oauth_provider_name: name.trim().to_owned(),
        })
    }
    pub(super) async fn admin_settings(&self) -> Result<AdminSettings, Error> {
        let mut tx = self.0.begin().await?;
        let cfg = settings_row(&mut tx, self).await?;
        tx.commit().await?;
        Ok(cfg)
    }
    pub(super) async fn update_settings(
        &self,
        who: &Subject,
        changes: &Changes,
        expected_rules: Option<&serde_json::Map<String, serde_json::Value>>,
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
        if let Some(expected) = expected_rules {
            super::gateway_rules::check(&before, expected)?;
        }
        if changes.totp_enabled == Some(true)
            && !before.public.totp_enabled
            && !before.totp_encryption_key_configured
        {
            return Err(Error::TotpKeyRequired);
        }
        let mut fields = Vec::new();
        if !changes.payment.panel_fields.is_empty() {
            crate::user_directory::payment_edit::save(&mut tx, &changes.payment)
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
        if let Some(url) = &changes.api_base_url
            && url != &before.public.api_base_url
        {
            sqlx::query("UPDATE panel_settings SET api_base_url=? WHERE singleton=1")
                .bind(url)
                .execute(&mut *tx)
                .await?;
            fields.push("api_base_url");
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
        fields.extend(super::channel_monitor::save(&mut tx, &before.monitor, changes).await?);
        fields.extend(super::platform::save(&mut tx, &before.platform, &changes.platform).await?);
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
        fields.extend(super::registration::save(&mut tx, changes).await?);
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
            sqlx::query(
                "UPDATE panel_settings SET site_name=coalesce(?,site_name),
                 site_subtitle=coalesce(?,site_subtitle),
                 backend_mode_enabled=coalesce(?,backend_mode_enabled) WHERE singleton=1",
            )
            .bind(&changes.site_name)
            .bind(&changes.site_subtitle)
            .bind(changes.backend_mode_enabled)
            .execute(&mut *tx)
            .await?;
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
}
