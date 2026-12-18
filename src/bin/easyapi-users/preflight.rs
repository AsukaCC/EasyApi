use super::{
    factor,
    stage::{Stage, Stats},
};
use anyhow::{Context, Result, anyhow, ensure};
use easyapi::wallet::Amount;
use ring::aead::LessSafeKey;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, SqliteConnection};
use std::collections::BTreeMap;

// Exact SHA256 of sorted `filename:trimmed_file_sha256\n` entries. A schema
// shared by several releases is reported as the pinned compatible revision.
const V89: &str = "385a7400af04b522122bcf9343009d8519955719";
const V103: &str = "895bbb145330b837e5bee817749dda7a13326dac";
const CHAIN_89: &str = "61e31703159a68eea074107eb89e8529bf2a3252899c65e6b3d346a68bd35c5f";
const CHAIN_103: &str = "bd769d7486375bae4f8f8265e7bb34c77e08b4c43f6d2d066ee346cddef5cbc7";
pub(super) const BUCKETS: [&str; 5] = [
    "recharge_balance",
    "bonus_balance",
    "frozen_recharge_balance",
    "frozen_bonus_balance",
    "total_recharged",
];

#[derive(Default, Serialize)]
pub struct Report {
    source_revision: &'static str,
    pub(super) scope: &'static str,
    pub changes_written: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<Stats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_stage_check: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallet_openings: Option<Stats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_stage: Option<Stats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity_stage: Option<Stats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub personal_key_stage: Option<Stats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub personal_key_check: Option<serde_json::Value>,
    pub(super) users: u64,
    archived: u64,
    admins: u64,
    disabled: u64,
    pub(super) totp_bound: u64,
    pub(super) wallet: BTreeMap<&'static str, Amount>,
    wallet_totals_complete: bool,
    pub(super) linked_rows: BTreeMap<String, i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tls_profile_references: Option<super::tls_profiles::ReferenceCounts>,
    pub issues: BTreeMap<&'static str, u64>,
}
impl Report {
    fn issue(&mut self, kind: &'static str) {
        *self.issues.entry(kind).or_default() += 1;
    }
}

async fn check_source(pg: &mut PgConnection) -> Result<&'static str> {
    // Refuse a role that can mutate application tables, even though this transaction itself is read-only.
    let unsafe_role:bool=sqlx::query_scalar("SELECT (SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname=current_user) OR EXISTS (SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname='public' AND c.relkind IN ('r','p') AND (has_table_privilege(c.oid,'INSERT,UPDATE,DELETE,TRUNCATE') OR has_any_column_privilege(c.oid,'INSERT,UPDATE'))) ")
        .fetch_one(&mut *pg).await.context("cannot check source role privileges")?;
    ensure!(
        !unsafe_role,
        "source must be a read-only, non-superuser role without BYPASSRLS"
    );
    let chain:Vec<(String,String)>=sqlx::query_as("SELECT filename,checksum FROM public.schema_migrations ORDER BY filename COLLATE \"C\" LIMIT 334").fetch_all(&mut *pg).await.context("cannot identify source migration chain")?;
    let mut h = Sha256::new();
    for (name, sum) in &chain {
        h.update(name);
        h.update(b":");
        h.update(sum);
        h.update(b"\n");
    }
    // Read one row past the longest known chain so a newer source never
    // passes the check by sharing a prefix with a supported version.
    let revision = match (chain.len(), hex::encode(h.finalize()).as_str()) {
        (332, CHAIN_89) => V89,
        (333, CHAIN_103) => V103,
        _ => anyhow::bail!(
            "unsupported source migration chain; inspect source revision before migration"
        ),
    };
    let shape:bool=sqlx::query_scalar("SELECT count(*) FILTER(WHERE column_name='id' AND data_type='uuid')=1 AND count(*) FILTER(WHERE column_name IN ('recharge_balance','bonus_balance','frozen_recharge_balance','frozen_bonus_balance','total_recharged','balance_notify_threshold') AND data_type='numeric' AND numeric_precision=20 AND numeric_scale=8)=6 AND count(*) FILTER(WHERE column_name IN ('balance','frozen_balance'))=0 FROM information_schema.columns WHERE table_schema='public' AND table_name='users'").fetch_one(pg).await.context("cannot inspect source user types")?;
    ensure!(shape, "unsupported source user ID or wallet schema");
    Ok(revision)
}

pub(super) async fn check_target(db: &mut SqliteConnection) -> Result<()> {
    let chain: Vec<(i64, bool, Vec<u8>)> =
        sqlx::query_as("SELECT version,success,checksum FROM _sqlx_migrations ORDER BY version")
            .fetch_all(db)
            .await
            .context("target is not an initialized EasyApi schema")?;
    let expected = sqlx::migrate!("./migrations");
    ensure!(
        expected.iter().count() == chain.len()
            && expected
                .iter()
                .zip(chain)
                .all(|(m, (v, ok, hash))| ok && m.version == v && m.checksum.as_ref() == hash),
        "unsupported target migration chain"
    );
    Ok(())
}

#[derive(sqlx::FromRow)]
struct User {
    id: String,
    email: String,
    role: String,
    status: String,
    archived: bool,
    bcrypt_ok: bool,
    totp_enabled: bool,
    encrypted: Option<String>,
    mfa_timestamp: bool,
    limits_ok: bool,
    signup_source: String,
    threshold_kind: String,
    threshold: Option<String>,
    notify_emails: Option<String>,
    recharge: String,
    bonus: String,
    frozen_recharge: String,
    frozen_bonus: String,
    total: String,
}
// bcrypt encodes a 16-byte salt and a 23-byte checksum without padding.
// The login decoder requires zero unused bits in each final base64 character.
const PAGE: &str = r#"SELECT id::text,email,role,status,deleted_at IS NOT NULL AS archived,
    password_hash COLLATE "C" ~ '^\$2[aby]\$(0[4-9]|1[0-6])\$[./A-Za-z0-9]{21}[.Oeu][./A-Za-z0-9]{30}[.CGKOSWaeimquy26]$' AS bcrypt_ok,
    totp_enabled, CASE WHEN totp_enabled THEN left(totp_secret_encrypted,4097) END AS encrypted,
    totp_enabled_at IS NOT NULL AS mfa_timestamp, concurrency>=0 AND rpm_limit>=0 AS limits_ok,
    signup_source,balance_notify_threshold_type AS threshold_kind,balance_notify_threshold::text AS threshold,
    CASE WHEN octet_length(balance_notify_extra_emails)<=65536 THEN balance_notify_extra_emails END AS notify_emails,
    recharge_balance::text AS recharge,bonus_balance::text AS bonus,frozen_recharge_balance::text AS frozen_recharge,
    frozen_bonus_balance::text AS frozen_bonus,total_recharged::text AS total
    FROM public.users u WHERE ($1::text IS NULL OR u.id>$1::text::uuid) ORDER BY u.id LIMIT 256"#;

fn inspect_user(u: &User, key: Option<&LessSafeKey>, r: &mut Report) -> Result<()> {
    r.users += 1;
    r.archived += u.archived as u64;
    r.admins += (u.role == "admin") as u64;
    r.disabled += (u.status == "disabled") as u64;
    if !matches!(u.role.as_str(), "admin" | "user") {
        r.issue("unsupported_role");
    }
    if !matches!(u.status.as_str(), "active" | "disabled") {
        r.issue("unsupported_status");
    }
    if !matches!(
        u.signup_source.as_str(),
        "email" | "linuxdo" | "wechat" | "oidc" | "github" | "google" | "dingtalk"
    ) {
        r.issue("unsupported_signup_source");
    }
    if u.email.len() > 254 || !email_address::EmailAddress::is_valid(&u.email) {
        r.issue("invalid_login_email");
    }
    if !u.bcrypt_ok {
        r.issue("unsupported_password_hash_or_cost");
    }
    if !u.limits_ok {
        r.issue("invalid_limits");
    }
    if !matches!(u.threshold_kind.as_str(), "fixed" | "percentage")
        || u.threshold
            .as_deref()
            .is_some_and(|s| Amount::parse(s).is_none())
        || u.notify_emails
            .as_deref()
            .and_then(super::notice_emails::user_recipients)
            .is_none()
    {
        r.issue("unsupported_balance_notice");
    }
    if u.totp_enabled {
        r.totp_bound += 1;
        match (u.encrypted.as_deref(), key) {
            (None | Some(""), _) => r.issue("mfa_material_missing"),
            (_, None) => r.issue("mfa_key_required"),
            (Some(cipher), Some(k)) if factor::seed(k, cipher).is_none() => {
                r.issue("mfa_material_invalid")
            }
            _ => {}
        }
        if !u.mfa_timestamp {
            r.issue("mfa_enabled_at_missing");
        }
    }
    for (i, (bucket, raw)) in BUCKETS
        .iter()
        .zip([
            &u.recharge,
            &u.bonus,
            &u.frozen_recharge,
            &u.frozen_bonus,
            &u.total,
        ])
        .enumerate()
    {
        let Some(amount) = Amount::parse(raw) else {
            r.wallet_totals_complete = false;
            r.issue("invalid_wallet_value");
            continue;
        };
        if (i == 2 || i == 3) && amount < Amount::default() {
            r.issue("negative_frozen_balance");
        }
        r.wallet
            .entry(bucket)
            .or_default()
            .add(amount)
            .ok_or_else(|| anyhow!("wallet total exceeds reconciliation range"))?;
    }
    Ok(())
}

pub async fn inspect(
    pg: &mut PgConnection,
    dest: &mut SqliteConnection,
    key: Option<&LessSafeKey>,
    stage: Option<&mut Stage>,
) -> Result<Report> {
    let mut src = pg
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await
        .context("cannot open read-only source snapshot")?;
    // Disable RLS filtering: a SELECT that would silently hide rows must fail, not undercount.
    sqlx::raw_sql("SET LOCAL search_path=pg_catalog; SET LOCAL row_security=off; SET LOCAL statement_timeout='120s'; SET LOCAL lock_timeout='5s'; SET LOCAL TIME ZONE 'UTC'; SET LOCAL DateStyle='ISO,YMD'").execute(&mut *src).await.context("cannot set source snapshot guards")?;
    let source_revision = check_source(&mut src).await?;
    let mut target = dest.begin().await.context("cannot open target snapshot")?;
    check_target(&mut target).await?;
    let mut report = Report {
        source_revision,
        scope: "platform_users_preflight_only",
        wallet_totals_complete: true,
        wallet: BUCKETS
            .into_iter()
            .map(|b| (b, Amount::default()))
            .collect(),
        ..Report::default()
    };
    // Match the target's ASCII NOCASE login semantics, not the PostgreSQL locale.
    let duplicates:i64=sqlx::query_scalar("SELECT coalesce(sum(n),0)::bigint FROM (SELECT count(*) n FROM public.users WHERE deleted_at IS NULL GROUP BY translate(email,'ABCDEFGHIJKLMNOPQRSTUVWXYZ','abcdefghijklmnopqrstuvwxyz') COLLATE \"C\" HAVING count(*)>1) d").fetch_one(&mut *src).await.context("cannot check active email uniqueness")?;
    if duplicates > 0 {
        report
            .issues
            .insert("source_active_email_conflict", duplicates as u64);
    }
    let mut cursor = None::<String>;
    loop {
        let users = sqlx::query_as::<_, User>(PAGE)
            .bind(&cursor)
            .fetch_all(&mut *src)
            .await
            .context("cannot read complete legacy users page")?;
        if users.is_empty() {
            break;
        }
        cursor = users.last().map(|u| u.id.clone());
        let mut keys = Vec::with_capacity(users.len());
        for u in &users {
            inspect_user(u, key, &mut report)?;
            keys.push((&u.id, &u.email, u.archived));
        }
        let conflicts:(i64,i64)=sqlx::query_as("WITH incoming AS (SELECT value->>0 id,value->>1 email,value->>2 archived FROM json_each(?)) SELECT coalesce(sum(EXISTS(SELECT 1 FROM users u WHERE u.id=i.id)),0),coalesce(sum(i.archived=0 AND EXISTS(SELECT 1 FROM users u WHERE u.email=i.email COLLATE NOCASE AND u.deleted_at IS NULL)),0) FROM incoming i").bind(serde_json::to_string(&keys)?).fetch_one(&mut *target).await.context("cannot compare target identities")?;
        for (name, n) in [
            ("target_id_conflict", conflicts.0),
            ("target_email_conflict", conflicts.1),
        ] {
            if n > 0 {
                *report.issues.entry(name).or_default() += n as u64;
            }
        }
    }
    // Exact related-table inventory, not a claim that these records have been validated or copied.
    for table in [
        "auth_identities",
        "auth_identity_channels",
        "passkey_credentials",
        "passkey_user_handles",
        "groups",
        "user_allowed_groups",
        "user_attribute_definitions",
        "user_attribute_values",
        "user_avatars",
        "announcements",
        "announcement_reads",
        "user_platform_quotas",
        "user_provider_default_grants",
        "promo_codes",
        "promo_code_usages",
        "redeem_codes",
        "user_affiliates",
        "user_affiliate_ledger",
        "affiliate_reward_backfill_runs",
        "scoped_admin_api_keys",
        "error_passthrough_rules",
        "audit_logs",
        "user_level_rule_assignments",
        "api_keys",
        "user_subscriptions",
        "wallet_transactions",
        "payment_orders",
    ] {
        let query = format!("SELECT count(*) FROM public.{table}");
        let count = sqlx::query_scalar(&query)
            .fetch_one(&mut *src)
            .await
            .context("cannot inventory a required related table")?;
        report.linked_rows.insert(table.into(), count);
    }
    if stage
        .as_ref()
        .is_none_or(|s| s.mode == super::Mode::Identities || s.want_history)
    {
        super::identities::inspect(&mut src, &mut report.issues).await?;
    }
    if let Some(stage) = stage {
        report.scope = match stage.mode {
            super::Mode::Wallets => "platform_users_pending_wallet_openings",
            super::Mode::Groups => "groups_grants_subscriptions_staging_only",
            super::Mode::Identities => "platform_identity_bindings_staging_only",
            super::Mode::CheckUsers => "platform_user_stage_preflight_only",
            super::Mode::Stage => "platform_users_encrypted_staging_only",
            super::Mode::Rehearse => "isolated_login_rehearsal_only",
            super::Mode::Access => "isolated_group_access_rehearsal_only",
            super::Mode::StageKeys => "personal_key_staging_only",
            super::Mode::CheckKeys => "personal_key_preflight_only",
            super::Mode::RehearseKeys => "isolated_personal_key_rehearsal_only",
        };
        if report.admins > 0 && !stage.include_admins {
            report
                .issues
                .insert("admins_not_acknowledged", report.admins);
        }
        if report.issues.is_empty() {
            stage.check_anchor(&mut target).await?;
            stage.collect(&mut src, key, report.users).await?;
            stage.collect_related(&mut src, &report.linked_rows).await?;
            if stage.want_history {
                let n:i64=sqlx::query_scalar("SELECT count(*) FROM public.auth_identities WHERE provider_type='email' AND provider_key='email'").fetch_one(&mut *src).await.context("cannot count source email identities")?;
                report
                    .linked_rows
                    .insert("email_login_identities".into(), n);
                let oauth: i64 = sqlx::query_scalar("SELECT count(*) FROM public.auth_identities WHERE provider_type IN ('github','google')")
                    .fetch_one(&mut *src).await.context("cannot count source email OAuth identities")?;
                report
                    .linked_rows
                    .insert("email_oauth_identities".into(), oauth);
                for (provider, inventory) in [
                    ("oidc", "oidc_oauth_identities"),
                    ("dingtalk", "dingtalk_oauth_identities"),
                ] {
                    let count: i64 = sqlx::query_scalar(
                        "SELECT count(*) FROM public.auth_identities WHERE provider_type=$1",
                    )
                    .bind(provider)
                    .fetch_one(&mut *src)
                    .await
                    .context("cannot count source OAuth identities")?;
                    report.linked_rows.insert(inventory.into(), count);
                }
                let (email, channels): (i64, i64) = sqlx::query_as(
                    "SELECT (SELECT count(*) FROM public.auth_identities WHERE provider_type='email'),
                            (SELECT count(*) FROM public.auth_identity_channels WHERE provider_type IN ('email','oidc','dingtalk'))")
                    .fetch_one(&mut *src).await.context("cannot inventory administrative identity bindings")?;
                report
                    .linked_rows
                    .insert("email_identity_documents".into(), email);
                report
                    .linked_rows
                    .insert("admin_identity_channels".into(), channels);
                let (identities, channels): (i64, i64) = sqlx::query_as(
                    "SELECT (SELECT count(*) FROM public.auth_identities WHERE provider_type='wechat'),
                            (SELECT count(*) FROM public.auth_identity_channels WHERE provider_type='wechat')")
                    .fetch_one(&mut *src).await.context("cannot inventory WeChat ownership")?;
                report
                    .linked_rows
                    .insert("wechat_oauth_identities".into(), identities);
                report
                    .linked_rows
                    .insert("wechat_oauth_channels".into(), channels);
            }
            if stage.mode.with_access() {
                stage.collect_rate_inputs(&mut src).await?;
            }
            if stage.want_history {
                let count = stage.collect_routes(&mut src).await?;
                report
                    .linked_rows
                    .insert("composite_model_routes".into(), count);
                stage.collect_history(&mut src).await?;
                stage.collect_errors(&mut src).await?;
                stage
                    .collect_wallet_history(&mut src, report.linked_rows["wallet_transactions"])
                    .await?;
                stage.collect_grants(&mut src).await?;
                stage.collect_holds(&mut src).await?;
                stage.collect_orders(&mut src).await?;
                stage.collect_stock(&mut src).await?;
                stage.collect_payment_config(&mut src, key).await?;
                stage.collect_creation_defaults(&mut src).await?;
                let grants: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM public.mcp_oauth_grants")
                        .fetch_one(&mut *src)
                        .await
                        .context("cannot inventory MCP grants")?;
                report.linked_rows.insert("mcp_oauth_grants".into(), grants);
                stage
                    .collect_directory_records(
                        &mut src,
                        [
                            report.linked_rows["user_attribute_definitions"],
                            report.linked_rows["user_attribute_values"],
                            grants,
                            report.linked_rows["user_avatars"],
                            report.linked_rows["announcements"],
                            report.linked_rows["announcement_reads"],
                        ],
                    )
                    .await?;
                for (name, count) in stage.collect_mcp_credentials(&mut src).await? {
                    report.linked_rows.insert(name.to_owned(), count);
                }
                stage.collect_usage_guide(&mut src).await?;
                let aggregates = stage.collect_dashboard_aggregation(&mut src).await?;
                report
                    .linked_rows
                    .insert("dashboard_aggregation_projection_rows".into(), aggregates);
                let cleanups = stage.collect_usage_cleanup(&mut src).await?;
                report
                    .linked_rows
                    .insert("usage_cleanup_tasks".into(), cleanups);
                let confirmations = stage.collect_cleanup_replays(&mut src).await?;
                report
                    .linked_rows
                    .insert("usage_cleanup_replays".into(), confirmations);
                let scope = easyapi::Store::LEGACY_BALANCE_SCOPE;
                let balance_receipts = stage
                    .collect_keyed_replays_with(
                        &mut src,
                        "admin-balance",
                        scope,
                        |id, policy| easyapi::Store::legacy_system_namespace(scope, id, policy),
                        |body| body.and_then(|raw| easyapi::Store::balance_confirmation(&raw)),
                    )
                    .await?;
                report
                    .linked_rows
                    .insert("admin_balance_receipts".into(), balance_receipts);
                let claude_resets = stage.collect_claude_resets(&mut src).await?;
                report
                    .linked_rows
                    .insert("claude_reset_records".into(), claude_resets);
                let import_scope = easyapi::Store::LEGACY_ACCOUNT_IMPORT_SCOPE;
                let imports = stage
                    .collect_keyed_replays_with(
                        &mut src,
                        "account-import",
                        import_scope,
                        |id, policy| {
                            easyapi::Store::legacy_system_namespace(import_scope, id, policy)
                        },
                        |body| {
                            body.as_deref()
                                .and_then(easyapi::Store::account_import_confirmation)
                        },
                    )
                    .await?;
                report
                    .linked_rows
                    .insert("account_import_replays".into(), imports);
                let duplicates = stage
                    .collect_keyed_replays(
                        &mut src,
                        "group-duplicate",
                        "admin.groups.duplicate",
                        |id, policy| {
                            easyapi::Store::legacy_system_namespace(
                                "admin.groups.duplicate",
                                id,
                                policy,
                            )
                        },
                    )
                    .await?;
                report
                    .linked_rows
                    .insert("group_duplicate_replays".into(), duplicates);
                let scope = easyapi::Store::LEGACY_ACCOUNT_DUPLICATE_SCOPE;
                let copies = stage
                    .collect_keyed_replays_with(
                        &mut src,
                        "account-duplicate-receipt",
                        scope,
                        |id, policy| easyapi::Store::legacy_system_namespace(scope, id, policy),
                        |body| {
                            body.as_deref()
                                .and_then(easyapi::Store::account_duplicate_confirmation)
                        },
                    )
                    .await?;
                report
                    .linked_rows
                    .insert("account_duplicate_replays".into(), copies);
                let restarts = stage.collect_restart_replays(&mut src).await?;
                report
                    .linked_rows
                    .insert("system_restart_replays".into(), restarts);
                for op in ["update", "rollback"] {
                    let scope = format!("admin.system.{op}");
                    let count = stage
                        .collect_keyed_replays(
                            &mut src,
                            &format!("system-{op}"),
                            &scope,
                            |id, policy| {
                                easyapi::Store::legacy_system_namespace(&scope, id, policy)
                            },
                        )
                        .await?;
                    report
                        .linked_rows
                        .insert(format!("system_{op}_replays"), count);
                }
                let backups = stage.collect_backup_records(&mut src).await?;
                report.linked_rows.insert("backup_records".into(), backups);
                for name in easyapi::Store::PLATFORM_PRESENTATION_KEYS
                    .into_iter()
                    .chain(easyapi::Store::LOGIN_AGREEMENT_KEYS)
                    .chain(easyapi::Store::MODEL_PLAZA_KEYS)
                    .chain(easyapi::Store::AVAILABLE_CHANNEL_KEYS)
                    .chain(easyapi::Store::MONITOR_SETTINGS_KEYS)
                {
                    stage.collect_display_setting(&mut src, name).await?;
                }
                stage.collect_panel_rate_limit(&mut src).await?;
                stage
                    .collect_setting(&mut src, "gemini_quota_policy")
                    .await?;
                let (deleted, export_settings) = stage.collect_account_profit(&mut src).await?;
                report
                    .linked_rows
                    .insert("account_export_settings".into(), export_settings);
                report
                    .linked_rows
                    .insert("soft_deleted_accounts".into(), deleted);
                let (plans, results, deleted_plans) =
                    stage.collect_scheduled_tests(&mut src).await?;
                report
                    .linked_rows
                    .insert("scheduled_test_plans".into(), plans);
                report
                    .linked_rows
                    .insert("scheduled_test_results".into(), results);
                report.linked_rows.insert(
                    "scheduled_test_plans_on_deleted_accounts".into(),
                    deleted_plans,
                );
                for archive in super::fingerprint_history::Archive::ALL {
                    let count = archive.collect(stage, &mut src).await?;
                    report.linked_rows.insert(archive.table().into(), count);
                }
                stage.collect_account_reasons(&mut src).await?;
                let (fallbacks, assigned, direct) = stage.collect_account_routes(&mut src).await?;
                report
                    .linked_rows
                    .insert("accounts_on_assigned_proxy".into(), assigned);
                report
                    .linked_rows
                    .insert("accounts_on_direct_route".into(), direct);
                report
                    .linked_rows
                    .insert("account_fallback_origins".into(), fallbacks);
                let linked = stage.collect_linked_shadows(&mut src).await?;
                report
                    .linked_rows
                    .insert("active_linked_shadows".into(), linked);
                use super::account_observations::Observations;
                for (archive, name) in [
                    (Observations::Ollama, "ollama_account_usage"),
                    (Observations::Billing, "account_billing_probes"),
                    (Observations::Protection, "account_protection_snapshots"),
                    (Observations::Fingerprint, "account_fingerprint_snapshots"),
                ] {
                    let rows = archive.collect(stage, &mut src).await?;
                    report.linked_rows.insert(name.into(), rows);
                }
                stage
                    .collect_setting(&mut src, easyapi::Store::BILLING_PROBE_SETTINGS)
                    .await?;
                stage
                    .collect_ops_alert_rules(&mut src, &mut report.linked_rows)
                    .await?;
                stage
                    .collect_ops_alert_history(&mut src, &mut report.linked_rows)
                    .await?;
                let billing_keys = stage.collect_billing_keys(&mut src).await?;
                report
                    .linked_rows
                    .insert("usage_billing_identities".into(), billing_keys);
                let mut redis_snapshot = super::prompt_cache::Cache::open().await?;
                if let Some(cache) = redis_snapshot.as_mut() {
                    stage.live_cache_audit =
                        Some(super::live_cache::audit(&mut src, cache, stage).await?);
                }
                stage
                    .collect_prompt_history(
                        &mut src,
                        &mut report.linked_rows,
                        redis_snapshot.as_mut(),
                    )
                    .await?;
                stage.collect_monitor_config(&mut src).await?;
                stage
                    .collect_monitor_errors(&mut src, &mut report.linked_rows)
                    .await?;
                stage
                    .collect_monitor_history(&mut src, &mut report.linked_rows)
                    .await?;
                report
                    .linked_rows
                    .insert("channel_monitor_v2_config".into(), 1);
                stage
                    .collect_account_groups(&mut src, &mut report.linked_rows)
                    .await?;
                stage
                    .collect_video_cache(&mut src, redis_snapshot.as_mut())
                    .await?;
                stage.collect_image_cache(redis_snapshot.as_mut()).await?;
                stage
                    .collect_openai_selections(&mut src, redis_snapshot.as_mut())
                    .await?;
                stage
                    .collect_anthropic_capacity(&mut src, redis_snapshot.as_mut())
                    .await?;
                stage
                    .collect_internal_errors(&mut src, redis_snapshot.as_mut())
                    .await?;
                stage.collect_voice_charges(&mut src).await?;
                stage
                    .collect_model_channels(&mut src, &mut report.linked_rows)
                    .await?;
                stage
                    .collect_error_rules(&mut src, report.linked_rows["error_passthrough_rules"])
                    .await?;
                stage
                    .collect_passkeys(
                        &mut src,
                        report.linked_rows["passkey_user_handles"],
                        report.linked_rows["passkey_credentials"],
                    )
                    .await?;
                stage
                    .collect_platform_quotas(&mut src, report.linked_rows["user_platform_quotas"])
                    .await?;
                stage.collect_balance_notices(&mut src).await?;
                stage.collect_quota_notices(&mut src).await?;
                stage
                    .collect_setting(&mut src, super::expiry_notice::ENABLED)
                    .await?;
                stage.collect_public_oidc(&mut src).await?;
                for name in easyapi::Store::ANTHROPIC_GATEWAY_KEYS {
                    stage.collect_setting(&mut src, name).await?;
                }
                stage.claude_version_synced_at = sqlx::query_scalar("SELECT floor(extract(epoch FROM updated_at))::bigint FROM public.settings WHERE key='claude_code_client_version_synced'")
                    .fetch_optional(&mut *src).await?;
                for name in easyapi::Store::MODEL_FALLBACK_KEYS {
                    stage.collect_setting(&mut src, name).await?;
                }
                stage.codex_version_synced_at = sqlx::query_scalar("SELECT floor(extract(epoch FROM updated_at))::bigint FROM public.settings WHERE key='openai_codex_client_version_synced'")
                    .fetch_optional(&mut *src).await?.flatten();
                for name in easyapi::Store::CODEX_VERSION_KEYS
                    .into_iter()
                    .chain(easyapi::Store::CODEX_CLIENT_KEYS)
                    .chain(easyapi::Store::openai_scheduler_weight_keys())
                    .chain(easyapi::Store::GROK_GATEWAY_KEYS)
                {
                    stage.collect_setting(&mut src, name).await?;
                }
                stage
                    .collect_setting(&mut src, easyapi::Store::ACCOUNT_SCHEDULING_THRESHOLDS)
                    .await?;
                stage
                    .collect_setting(&mut src, easyapi::Store::OPENCODE_GO_USAGE_SETTINGS)
                    .await?;
                stage
                    .collect_setting(&mut src, easyapi::Store::OLLAMA_CLOUD_USAGE_SETTINGS)
                    .await?;
                for name in easyapi::Store::OPS_SETTING_KEYS {
                    stage.collect_setting(&mut src, name).await?;
                }
                stage.collect_setting(&mut src, "admin_api_key").await?;
                stage.collect_captcha_settings(&mut src).await?;
                for name in easyapi::Store::EMAIL_OAUTH_KEYS {
                    stage.collect_setting(&mut src, name).await?;
                }
                for name in easyapi::Store::PRIVATE_OIDC_KEYS {
                    stage.collect_setting(&mut src, name).await?;
                }
                for name in easyapi::Store::DINGTALK_CONNECT_KEYS {
                    stage.collect_setting(&mut src, name).await?;
                }
                for name in easyapi::Store::WECHAT_CONNECT_KEYS {
                    stage.collect_setting(&mut src, name).await?;
                }
                for name in easyapi::Store::SMTP_SETTING_KEYS {
                    stage.collect_setting(&mut src, name).await?;
                }
                stage
                    .collect_setting(&mut src, easyapi::Store::UNSUBSCRIBE_SECRET_SETTING)
                    .await?;
                stage.collect_setting(&mut src, "api_base_url").await?;
                for name in easyapi::Store::notification_template_keys() {
                    stage.collect_setting(&mut src, &name).await?;
                }
                for kind in super::notification_records::Records::ALL {
                    let count = stage.collect_notification_records(&mut src, kind).await?;
                    report.linked_rows.insert(kind.table().into(), count);
                }
                stage.collect_ticket_history(&mut src).await?;
                stage
                    .collect_provider_grants(
                        &mut src,
                        report.linked_rows["user_provider_default_grants"],
                    )
                    .await?;
                for name in easyapi::Store::auth_source_setting_names() {
                    stage.collect_setting(&mut src, &name).await?;
                }
                for name in easyapi::Store::REGISTRATION_SETTINGS {
                    stage.collect_setting(&mut src, name).await?;
                }
                for name in easyapi::Store::affiliate_setting_names() {
                    stage.collect_setting(&mut src, name).await?;
                }
                for name in easyapi::Store::FORWARDED_IP_SETTINGS {
                    stage.collect_setting(&mut src, name).await?;
                }
                for (name, _) in super::security_settings::ROW_SETTINGS {
                    stage.collect_setting(&mut src, name).await?;
                }
                for name in easyapi::Store::SECURITY_SETTINGS
                    .into_iter()
                    .chain(super::security_settings::FACTOR_SETTINGS)
                {
                    stage.collect_setting(&mut src, name).await?;
                }
                stage
                    .collect_web_search(&mut src, redis_snapshot.as_mut())
                    .await?;
                stage
                    .collect_promos(
                        &mut src,
                        [
                            report.linked_rows["promo_codes"],
                            report.linked_rows["promo_code_usages"],
                        ],
                    )
                    .await?;
                stage
                    .collect_scoped_keys(&mut src, report.linked_rows["scoped_admin_api_keys"])
                    .await?;
                report.tls_profile_references =
                    Some(super::tls_profiles::account_references(&mut src).await?);
                let profile_count: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM public.tls_fingerprint_profiles")
                        .fetch_one(&mut *src)
                        .await?;
                report
                    .linked_rows
                    .insert(super::tls_profiles::TABLE.name.into(), profile_count);
                for (table, order) in [
                    (&super::promo::REDEEM_CODES, "id"),
                    (&super::affiliates::PROFILES, "user_id"),
                    (&super::affiliates::LEDGER, "id"),
                    (&super::affiliates::BACKFILLS, "id"),
                    (&super::audit_logs::AUDIT_LOGS, "id"),
                    (&super::tls_profiles::TABLE, "id"),
                ] {
                    table.check(&mut src).await?;
                    let count = report.linked_rows[table.name];
                    stage.write_frame(table.name, &count.to_be_bytes())?;
                    table.collect_ordered(&mut src, stage, count, order).await?;
                }
                stage.collect_pending_subscriptions(&mut src).await?;
                stage.collect_cards(&mut src).await?;
                stage.collect_reset_keys(&mut src).await?;
                use super::weekly_replays::Operation;
                for op in [
                    Operation::Weekly,
                    Operation::Issue,
                    Operation::Extend,
                    Operation::BulkAction,
                ] {
                    stage.collect_batch_keys(&mut src, op).await?;
                }
                stage.collect_scoped_replays(&mut src).await?;
            }
        }
    }
    target
        .rollback()
        .await
        .context("cannot close target snapshot")?;
    src.rollback()
        .await
        .context("cannot close source snapshot")?;
    Ok(report)
}
