//! Offline migration commands. Never expose these through the panel or log database errors/DSNs.
mod access;
mod account_fallback;
mod account_groups;
mod account_import_replays;
mod account_observations;
mod account_profit;
mod account_reasons;
mod account_selection;
mod affiliates;
mod anthropic_capacity;
mod antigravity_internal_errors;
mod archive;
mod audit_logs;
mod auth_source_settings;
mod backup_records;
mod balance_notices;
mod balance_replays;
mod billing_dedup;
mod candidate;
mod captcha;
mod channel_monitor;
mod claude_reset;
mod cleanup_replays;
mod composite_routes;
mod creation_defaults;
mod dashboard_aggregation;
mod display_settings;
mod duplicate_replays;
mod error_archive;
mod error_rules;
mod expiry_notice;
mod extend_receipt;
mod factor;
mod fingerprint_history;
mod identities;
mod image_cache;
mod install_replays;
mod key_stage;
mod linked_shadows;
mod live_cache;
mod mcp;
mod model_channels;
mod monitor_errors;
mod monitor_history;
mod notice_emails;
mod notification_records;
mod oidc_settings;
mod openings;
mod ops_alert_history;
mod ops_alert_rules;
mod panel_rate_limit;
mod passkeys;
mod payment_config;
mod payment_orders;
mod pending_subscriptions;
mod platform_quotas;
mod preflight;
mod promo;
mod prompt_cache;
mod prompt_history;
mod provider_grants;
mod quota_notices;
mod receipt_table;
mod rehearsal;
mod related_stage;
mod reset_cards;
mod reset_replays;
mod restart_replays;
mod scheduled_tests;
mod scoped_keys;
mod scoped_replays;
mod security_settings;
mod smtp;
mod stage;
mod stock_inventory;
mod support_tickets;
mod tls_profiles;
mod usage_cleanup;
mod usage_guide;
mod user_attributes;
mod video_cache;
mod voice_charges;
mod wallet_grants;
mod wallet_history;
mod wallet_holds;
mod web_search;
mod weekly_replays;

use anyhow::{Context, Result, anyhow, bail, ensure};
use sqlx::{
    ConnectOptions, Connection, PgConnection, SqliteConnection,
    postgres::{PgConnectOptions, PgSslMode},
    sqlite::SqliteConnectOptions,
};
use std::{env, net::IpAddr, path::Path, process::ExitCode, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Stage,
    CheckUsers,
    Wallets,
    Groups,
    Identities,
    Rehearse,
    Access,
    StageKeys,
    CheckKeys,
    RehearseKeys,
}
impl Mode {
    fn is_rehearsal(self) -> bool {
        matches!(self, Self::Rehearse | Self::Access | Self::RehearseKeys)
    }
    fn with_access(self) -> bool {
        matches!(self, Self::Access | Self::RehearseKeys)
    }
}

async fn execute(
    target: &Path,
    staging: Option<(uuid::Uuid, bool, Mode)>,
    output: Option<candidate::Output<'_>>,
) -> Result<bool> {
    if let Some(candidate::Output::Publish(dir)) = output {
        candidate::check_destination(dir)?;
    }
    let url = env::var("EASYAPI_LEGACY_PG_URL")
        .map_err(|_| anyhow!("set EASYAPI_LEGACY_PG_URL for the read-only source"))?;
    let mut options: PgConnectOptions = url
        .parse()
        .map_err(|_| anyhow!("invalid PostgreSQL connection settings"))?;
    let local = options.get_socket().is_some()
        || options
            .get_host()
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    // Plaintext is allowed only when explicitly chosen for a local fixture or socket.
    if !(local && matches!(options.get_ssl_mode(), PgSslMode::Disable)) {
        options = options.ssl_mode(PgSslMode::VerifyFull);
    }
    let mut source = tokio::time::timeout(
        Duration::from_secs(10),
        PgConnection::connect_with(&options.disable_statement_logging()),
    )
    .await
    .map_err(|_| anyhow!("source connection timed out"))?
    .map_err(|_| anyhow!("cannot open read-only PostgreSQL source (check TLS and role)"))?;
    ensure!(target.is_file(), "target SQLite file does not exist");
    let mut dest = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(target)
            .read_only(true)
            .pragma("trusted_schema", "off")
            .pragma("query_only", "on")
            .disable_statement_logging(),
    )
    .await
    .map_err(|_| anyhow!("cannot open target read-only"))?;
    let mut stage = match staging {
        Some((id, admins, mode)) => Some(stage::Stage::open(target, id, admins, mode)?),
        None => None,
    };
    if let Some(s) = stage.as_mut() {
        s.want_history = output.is_some();
    }
    let key = factor::old_key()?;
    let mut report =
        preflight::inspect(&mut source, &mut dest, key.as_ref(), stage.as_mut()).await?;
    drop(source);
    if let Some(output) = output {
        report.scope = match output {
            candidate::Output::Publish(_) => "isolated_persistent_panel_candidate_only",
            candidate::Output::Verify => "history_candidate_preflight_only",
        };
    }
    if let Some(mut stage) = stage
        && report.issues.is_empty()
    {
        if stage.mode.is_rehearsal() {
            return rehearsal::run(stage, dest, report, output, key.as_ref()).await;
        }
        if stage.mode == Mode::CheckUsers {
            let stats = stage.apply(&mut dest, &report.wallet, None).await?;
            if stats.conflicts > 0 {
                report.issues.insert("staging_conflicts", stats.conflicts);
            }
            report.user_stage_check = Some(serde_json::json!({
                "new": stats.inserted, "unchanged": stats.unchanged, "conflicts": stats.conflicts,
                "would_insert": if stats.conflicts == 0 { stats.inserted } else { 0 }
            }));
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(report.issues.is_empty());
        }
        if stage.mode == Mode::CheckKeys {
            let stats = stage.apply(&mut dest, &report.wallet, None).await?;
            if stats.conflicts > 0 {
                report
                    .issues
                    .insert("personal_key_preflight_conflicts", stats.conflicts);
            }
            report.personal_key_check = Some(
                serde_json::json!({"would_insert":stats.inserted,"unchanged":stats.unchanged,"conflicts":stats.conflicts,"record_issues":stats.record_issues}),
            );
            println!("{}", serde_json::to_string_pretty(&report)?);
            return Ok(report.issues.is_empty());
        }
        let mut writable = SqliteConnection::connect_with(
            &SqliteConnectOptions::new()
                .filename(target)
                .create_if_missing(false)
                .foreign_keys(true)
                .synchronous(sqlx::sqlite::SqliteSynchronous::Full)
                .pragma("trusted_schema", "off")
                .disable_statement_logging(),
        )
        .await
        .context("cannot open existing target for staging")?;
        let mode = stage.mode;
        let stats = stage.apply(&mut writable, &report.wallet, None).await?;
        report.changes_written = stats.inserted;
        if stats.conflicts > 0 {
            report.issues.insert(
                match mode {
                    Mode::Wallets => "wallet_opening_conflicts",
                    Mode::Groups => "group_staging_conflicts",
                    Mode::Identities => "identity_staging_conflicts",
                    Mode::Stage => "staging_conflicts",
                    Mode::StageKeys => "personal_key_staging_conflicts",
                    Mode::Rehearse
                    | Mode::Access
                    | Mode::RehearseKeys
                    | Mode::CheckKeys
                    | Mode::CheckUsers => {
                        unreachable!()
                    }
                },
                stats.conflicts,
            );
        }
        match mode {
            Mode::Stage => report.stage = Some(stats),
            Mode::Wallets => report.wallet_openings = Some(stats),
            Mode::Groups => report.group_stage = Some(stats),
            Mode::Identities => report.identity_stage = Some(stats),
            Mode::StageKeys => report.personal_key_stage = Some(stats),
            Mode::Rehearse
            | Mode::Access
            | Mode::RehearseKeys
            | Mode::CheckKeys
            | Mode::CheckUsers => unreachable!(),
        }
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(report.issues.is_empty())
}

async fn run() -> Result<bool> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [command, target] if command == "check" => execute(target.as_ref(), None, None).await,
        [command, target, source, directory, rest @ ..]
            if command == "build-candidate"
                && (rest.is_empty() || (rest.len() == 1 && rest[0] == "--include-admins")) =>
        {
            execute(
                target.as_ref(),
                Some((source_id(source)?, !rest.is_empty(), Mode::RehearseKeys)),
                Some(candidate::Output::Publish(directory.as_ref())),
            )
            .await
        }
        [command, target, source, rest @ ..]
            if (command == "stage"
                || command == "check"
                || command == "prepare-wallets"
                || command == "stage-groups"
                || command == "stage-identities"
                || command == "stage-keys"
                || command == "check-keys"
                || command == "check-history"
                || command == "rehearse-keys"
                || command == "rehearse-access"
                || command == "rehearse-login")
                && (rest.is_empty() || (rest.len() == 1 && rest[0] == "--include-admins")) =>
        {
            let source = source_id(source)?;
            execute(
                target.as_ref(),
                Some((
                    source,
                    !rest.is_empty(),
                    if command == "check" {
                        Mode::CheckUsers
                    } else if command == "stage" {
                        Mode::Stage
                    } else if command == "stage-keys" {
                        Mode::StageKeys
                    } else if command == "check-keys" {
                        Mode::CheckKeys
                    } else if command == "rehearse-keys" || command == "check-history" {
                        Mode::RehearseKeys
                    } else if command == "rehearse-login" {
                        Mode::Rehearse
                    } else if command == "rehearse-access" {
                        Mode::Access
                    } else if command == "stage-groups" {
                        Mode::Groups
                    } else if command == "stage-identities" {
                        Mode::Identities
                    } else {
                        Mode::Wallets
                    },
                )),
                (command == "check-history").then_some(candidate::Output::Verify),
            )
            .await
        }
        _ => bail!(
            "usage: easyapi-users check EXISTING_TARGET_SQLITE | (check|stage|prepare-wallets|stage-groups|stage-identities|check-keys|stage-keys|rehearse-login|rehearse-access|rehearse-keys|check-history) EXISTING_TARGET_SQLITE SOURCE_UUID [--include-admins] | build-candidate STAGING_SQLITE SOURCE_UUID NEW_DIRECTORY --include-admins"
        ),
    }
}

fn source_id(source: &std::ffi::OsStr) -> Result<uuid::Uuid> {
    source
        .to_str()
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
        .filter(|id| !id.is_nil())
        .ok_or_else(|| anyhow!("provide a stable, non-nil source UUID"))
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(e) => {
            // Driver diagnostics can include database values. Fail with an operation label, never a source chain.
            eprintln!("Migration check or staging failed: {e}");
            ExitCode::FAILURE
        }
    }
}
