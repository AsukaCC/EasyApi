mod sync;
use super::{Changes, Error};
use serde::Serialize;
use sqlx::{FromRow, SqliteConnection};

pub(super) const MIN: &str = "min_claude_code_version";
pub(super) const MAX: &str = "max_claude_code_version";

pub(super) const CLIENT: &str = "claude_code_client_version";
pub(super) const SYNCED: &str = "claude_code_client_version_synced";
pub(super) const AUTO_SYNC: &str = "claude_code_version_auto_sync_enabled";
const PIN: &str = "2.1.321";

fn compare(left: &str, right: &str) -> std::cmp::Ordering {
    fn parts(version: &str) -> impl Iterator<Item = (usize, &str)> {
        version.split('.').map(|s| (s.len(), s))
    }
    parts(left).cmp(parts(right))
}

fn supported(raw: &str) -> bool {
    let parts: Vec<_> = raw.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|s| {
            !s.is_empty()
                && s.bytes().all(|b| b.is_ascii_digit())
                && (s.len() == 1 || !s.starts_with('0'))
        })
        && compare(raw, PIN).is_ge()
}

fn normalized(raw: &str) -> Option<&str> {
    let raw = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    supported(raw).then_some(raw)
}

fn serialize_version<S: serde::Serializer>(value: &str, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(normalized(value).unwrap_or_default())
}

#[derive(Serialize, FromRow)]
pub(crate) struct Bounds {
    #[serde(serialize_with = "serialize_version")]
    claude_code_client_version: String,
    #[serde(serialize_with = "serialize_version")]
    claude_code_client_version_synced: String,
    claude_code_version_auto_sync_enabled: bool,
    min_claude_code_version: String,
    max_claude_code_version: String,
}

pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Bounds, sqlx::Error> {
    sqlx::query_as("SELECT coalesce((SELECT value FROM anthropic_gateway_settings WHERE name=?),'') AS min_claude_code_version, coalesce((SELECT value FROM anthropic_gateway_settings WHERE name=?),'') AS max_claude_code_version, coalesce((SELECT value FROM anthropic_gateway_settings WHERE name=?),'') AS claude_code_client_version, coalesce((SELECT value FROM anthropic_gateway_settings WHERE name=?),'') AS claude_code_client_version_synced,
        EXISTS(SELECT 1 FROM anthropic_gateway_settings WHERE name=? AND value='true') AS claude_code_version_auto_sync_enabled")
        .bind(MIN).bind(MAX).bind(CLIENT).bind(SYNCED).bind(AUTO_SYNC).fetch_one(db).await
}

impl Bounds {
    pub(crate) fn outbound(&self) -> String {
        normalized(&self.claude_code_client_version)
            .or_else(|| normalized(&self.claude_code_client_version_synced))
            .map(str::to_owned)
            .or_else(|| {
                std::env::var("SUB2API_CLAUDE_CLI_VERSION")
                    .ok()
                    .map(|v| v.trim().to_owned())
                    .filter(|v| supported(v))
            })
            .unwrap_or_else(|| PIN.into())
    }
    pub(crate) fn rejection(&self, version: &str) -> Option<String> {
        fn parts(version: &str) -> [i64; 3] {
            let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
            std::array::from_fn(|_| parts.next().and_then(|p| p.parse().ok()).unwrap_or(0))
        }
        let current = parts(version);
        let min = &self.min_claude_code_version;
        let max = &self.max_claude_code_version;
        if !min.is_empty() && current < parts(min) {
            Some(format!(
                "Your Claude Code version ({version}) is below the minimum required version ({min}). Please update: npm update -g @anthropic-ai/claude-code"
            ))
        } else if !max.is_empty() && current > parts(max) {
            Some(format!(
                "Your Claude Code version ({version}) exceeds the maximum allowed version ({max}). Please downgrade: npm install -g @anthropic-ai/claude-code@{max} && set CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 to prevent auto-upgrade"
            ))
        } else {
            None
        }
    }
}

pub(super) fn components(value: &str, error: &'static str) -> Result<Option<[i64; 3]>, Error> {
    if value.is_empty() {
        return Ok(None);
    }
    let mut parts = value.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts
            .next()
            .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            .ok_or(Error::ClientVersion(error))?;
        // The fixed upstream compares an overflowing component as zero.
        *number = part.parse().unwrap_or(0);
    }
    if parts.next().is_some() {
        return Err(Error::ClientVersion(error));
    }
    Ok(Some(numbers))
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Bounds,
    changes: &Changes,
) -> Result<Vec<&'static str>, Error> {
    if changes.min_claude_code_version.is_none()
        && changes.max_claude_code_version.is_none()
        && changes.claude_code_client_version.is_none()
        && changes.claude_code_version_auto_sync_enabled.is_none()
    {
        return Ok(Vec::new());
    }
    let low = changes.min_claude_code_version.as_deref();
    let high = changes.max_claude_code_version.as_deref();
    let min = components(
        low.unwrap_or_default(),
        "min_claude_code_version must be empty or a valid semver (e.g. 2.1.63)",
    )?;
    let max = components(
        high.unwrap_or_default(),
        "max_claude_code_version must be empty or a valid semver (e.g. 3.0.0)",
    )?;
    if min.zip(max).is_some_and(|(a, b)| a > b) {
        return Err(Error::ClientVersion(
            "max_claude_code_version must be greater than or equal to min_claude_code_version",
        ));
    }
    let client = changes.claude_code_client_version.as_deref().map(str::trim);
    if client.is_some_and(|s| !s.is_empty() && normalized(s).is_none()) {
        return Err(Error::ClientVersion(
            "claude_code_client_version must be empty or a valid version (e.g. 2.1.258)",
        ));
    }
    let client = client.map(|s| normalized(s).unwrap_or_default());
    let mut fields = Vec::new();
    if let Some(enabled) = changes.claude_code_version_auto_sync_enabled {
        sqlx::query("INSERT INTO anthropic_gateway_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
            .bind(AUTO_SYNC).bind(if enabled {"true"} else {"false"}).execute(&mut *db).await?;
        if before.claude_code_version_auto_sync_enabled != enabled {
            fields.push(AUTO_SYNC);
        }
    }
    for (name, old, value) in [
        (CLIENT, &before.claude_code_client_version, client),
        (MIN, &before.min_claude_code_version, low),
        (MAX, &before.max_claude_code_version, high),
    ] {
        if let Some(value) = value.filter(|value| *value != old) {
            sqlx::query("INSERT INTO anthropic_gateway_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
                .bind(name).bind(value).execute(&mut *db).await?;
            fields.push(name);
        }
    }
    Ok(fields)
}
