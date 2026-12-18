use super::{AUTO_SYNC, SYNCED, compare, normalized};
use crate::{Store, settings::system_updates::github};
use anyhow::{Result, anyhow};
use serde::Deserialize;
use std::time::Duration;
use tokio::time::{MissedTickBehavior, interval, timeout};

const REPOSITORY: &str = "anthropics/claude-code";
const INTERVAL: Duration = Duration::from_secs(3600);

#[derive(Default, Deserialize)]
#[serde(default)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

impl Release {
    fn version(&self) -> Option<&str> {
        if self.draft || self.prerelease {
            return None;
        }
        normalized(self.tag_name.trim().strip_prefix('v')?)
    }
}

async fn latest(store: &Store) -> Result<String> {
    if let Ok(release) = github::fetch::<Release>(store, REPOSITORY, "/latest").await
        && let Some(version) = release.version()
    {
        return Ok(version.to_owned());
    }
    let releases: Vec<Option<Release>> = github::fetch(store, REPOSITORY, "?per_page=30")
        .await
        .map_err(|e| anyhow!(e))?;
    releases
        .iter()
        .flatten()
        .filter_map(Release::version)
        .max_by(|a, b| compare(a, b))
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("no supported stable release"))
}

async fn enabled(db: &mut sqlx::SqliteConnection) -> Result<bool, sqlx::Error> {
    let value: Option<String> =
        sqlx::query_scalar("SELECT value FROM anthropic_gateway_settings WHERE name=?")
            .bind(AUTO_SYNC)
            .fetch_optional(db)
            .await?;
    Ok(value.is_some_and(|s| s.trim() == "true"))
}

async fn tick(store: &Store, initial: bool) -> Result<()> {
    {
        let mut db = store.0.acquire().await?;
        if !enabled(&mut db).await? {
            return Ok(());
        }
        if initial {
            let recent: Option<String> = sqlx::query_scalar("SELECT value FROM anthropic_gateway_settings WHERE name=? AND synced_at>unixepoch()-?")
                .bind(SYNCED).bind(INTERVAL.as_secs() as i64).fetch_optional(&mut *db).await?;
            if recent.as_deref().and_then(normalized).is_some() {
                return Ok(());
            }
        }
    }
    let next = latest(store).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if enabled(&mut tx).await? {
        let current: Option<String> =
            sqlx::query_scalar("SELECT value FROM anthropic_gateway_settings WHERE name=?")
                .bind(SYNCED)
                .fetch_optional(&mut *tx)
                .await?;
        if current
            .as_deref()
            .and_then(normalized)
            .is_none_or(|v| compare(&next, v).is_gt())
        {
            sqlx::query("INSERT INTO anthropic_gateway_settings(name,value,synced_at) VALUES(?,?,unixepoch())
                ON CONFLICT(name) DO UPDATE SET value=excluded.value,synced_at=excluded.synced_at")
                .bind(SYNCED).bind(next).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

impl Store {
    pub async fn run_claude_version_sync(&self) {
        let mut timer = interval(INTERVAL);
        timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut initial = true;
        loop {
            timer.tick().await;
            if !matches!(
                timeout(Duration::from_secs(30), tick(self, initial)).await,
                Ok(Ok(()))
            ) {
                self.log_warning(
                    "settings.claude_version",
                    "Claude Code version sync deferred",
                );
            }
            initial = false;
        }
    }
}
