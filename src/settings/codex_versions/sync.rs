use super::{SYNCED, components, normalized, read};
use crate::{Store, settings::system_updates::github};
use anyhow::{Result, anyhow};
use serde::Deserialize;
use std::time::Duration;
use tokio::time::{MissedTickBehavior, interval, timeout};

const REPO: &str = "openai/codex";
const INTERVAL: Duration = Duration::from_secs(6 * 3600);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

impl Release {
    fn stable(&self) -> Option<&str> {
        if self.draft || self.prerelease {
            return None;
        }
        normalized(self.tag_name.trim().strip_prefix("rust-v")?).filter(|s| !s.contains('-'))
    }
}

async fn latest(store: &Store) -> Result<String> {
    if let Ok(release) = github::fetch::<Release>(store, REPO, "/latest").await
        && let Some(v) = release.stable()
    {
        return Ok(v.into());
    }
    let releases: Vec<Option<Release>> =
        github::fetch_with_limit(store, REPO, "?per_page=30", 24 << 20)
            .await
            .map_err(|e| anyhow!(e))?;
    releases
        .iter()
        .flatten()
        .filter_map(Release::stable)
        .max_by_key(|v| components(v))
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("no stable Codex release"))
}

async fn tick(store: &Store, initial: bool) -> Result<()> {
    let current = read(&mut *store.0.acquire().await?).await?;
    if !current.auto
        || (initial
            && normalized(&current.synced).is_some()
            && current.synced_at.is_some_and(|t| {
                t > chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp()
                    - INTERVAL.as_secs() as i64
            }))
    {
        return Ok(());
    }
    let next = latest(store).await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let current = read(&mut tx).await?;
    if current.auto && normalized(&current.synced).is_none_or(|s| components(&next) > components(s))
    {
        sqlx::query("INSERT INTO codex_version_settings(name,value,synced_at) VALUES(?,?,unixepoch()) ON CONFLICT(name) DO UPDATE SET value=excluded.value,synced_at=excluded.synced_at")
            .bind(SYNCED).bind(next).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

impl Store {
    pub async fn run_codex_version_sync(&self) {
        let mut timer = interval(INTERVAL);
        timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut initial = true;
        loop {
            timer.tick().await;
            if !matches!(
                timeout(Duration::from_secs(30), tick(self, initial)).await,
                Ok(Ok(()))
            ) {
                self.log_warning("settings.codex_version", "Codex version sync deferred");
            }
            initial = false;
        }
    }
}
