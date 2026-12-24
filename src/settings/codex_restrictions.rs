//! Admin settings for the fixed upstream Codex client restriction policy.
use super::{Changes, Error};
use crate::Store;
use serde::{
    Deserialize, Deserializer,
    de::{IgnoredAny, MapAccess, Visitor},
};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;

const MIN: &str = "min_codex_version";
const MAX: &str = "max_codex_version";
const DENY: &str = "codex_cli_only_blacklist";
const ALLOW: &str = "codex_cli_only_whitelist";
const APP_SERVER: &str = "codex_cli_only_allow_app_server_clients";
const SIGNALS: &str = "codex_cli_only_engine_fingerprint_signals";
const DEFAULT_SIGNALS: &str = concat!(
    r#"[{"type":"header_prefix","match":["x-codex-"],"required":true},"#,
    r#"{"type":"header_exact","match":["session-id","session_id"],"required":false},"#,
    r#"{"type":"header_exact","match":["thread-id","thread_id"],"required":false},"#,
    r#"{"type":"body_path","match":["client_metadata.x-codex-window-id","client_metadata.x-codex-installation-id"],"required":false}]"#,
);

impl Store {
    pub const CODEX_CLIENT_KEYS: [&'static str; 6] = [MIN, MAX, DENY, ALLOW, APP_SERVER, SIGNALS];
}

fn visible(key: &str, value: &str) -> Value {
    match key {
        APP_SERVER => (value == "true").into(),
        SIGNALS => match value.trim() {
            "" => DEFAULT_SIGNALS.into(),
            s => s.into(),
        },
        _ => value.into(),
    }
}

pub(super) async fn read(db: &mut SqliteConnection) -> Result<Map<String, Value>, sqlx::Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM codex_client_settings")
            .fetch_all(db)
            .await?;
    let mut result: Map<String, Value> = Store::CODEX_CLIENT_KEYS
        .into_iter()
        .map(|k| (k.into(), visible(k, "")))
        .collect();
    for (key, raw) in rows {
        let value = visible(&key, &raw);
        result.insert(key, value);
    }
    Ok(result)
}

// The two upstream JSON structs have the same string/list/boolean layout but
// different field names. Go accepts case variants, unknown keys and JSON null.
#[derive(Default)]
struct Entry<const SIGNAL: bool> {
    label: String,
    markers: Vec<Option<String>>,
}
impl<'de, const SIGNAL: bool> Deserialize<'de> for Entry<SIGNAL> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Fields<const SIGNAL: bool>;
        impl<'de, const SIGNAL: bool> Visitor<'de> for Fields<SIGNAL> {
            type Value = Entry<SIGNAL>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a client policy entry")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let (label, markers, flag) = if SIGNAL {
                    ("type", "match", "required")
                } else {
                    ("originator", "ua_contains", "skip_engine_fingerprint")
                };
                let mut entry = Entry::default();
                while let Some(key) = map.next_key::<String>()? {
                    if key.eq_ignore_ascii_case(label) {
                        if let Some(value) = map.next_value::<Option<String>>()? {
                            entry.label = value;
                        }
                    } else if key.eq_ignore_ascii_case(markers) {
                        entry.markers = map
                            .next_value::<Option<Vec<Option<String>>>>()?
                            .unwrap_or_default();
                    } else if key.eq_ignore_ascii_case(flag) {
                        map.next_value::<Option<bool>>()?;
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(entry)
            }
        }
        d.deserialize_map(Fields::<SIGNAL>)
    }
}

fn entries<const SIGNAL: bool>(raw: &str, key: &str) -> Result<Vec<Option<Entry<SIGNAL>>>, Error> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str::<Option<Vec<Option<Entry<SIGNAL>>>>>(raw.trim())
        .map(Option::unwrap_or_default)
        .map_err(|_| {
            let shape = if SIGNAL {
                "{type, match[], required}"
            } else {
                "{originator, ua_contains}"
            };
            Error::ClientPolicy(format!(
                "{key} must be empty or a valid JSON array of {shape}"
            ))
        })
}

fn components(value: &str, error: &'static str) -> Result<Option<[i64; 3]>, Error> {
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

fn validate(changes: &Changes) -> Result<(), Error> {
    let min = components(
        changes.min_codex_version.as_deref().unwrap_or_default(),
        "min_codex_version must be empty or a valid semver (e.g. 0.141.0)",
    )?;
    let max = components(
        changes.max_codex_version.as_deref().unwrap_or_default(),
        "max_codex_version must be empty or a valid semver (e.g. 0.200.0)",
    )?;
    if min.zip(max).is_some_and(|(lo, hi)| lo > hi) {
        return Err(Error::ClientVersion(
            "max_codex_version must be greater than or equal to min_codex_version",
        ));
    }
    if let Some(raw) = &changes.codex_cli_only_blacklist {
        entries::<false>(raw, DENY)?;
    }
    if let Some(raw) = &changes.codex_cli_only_whitelist {
        for (i, entry) in entries::<false>(raw, ALLOW)?.into_iter().enumerate() {
            let entry = entry.unwrap_or_default();
            if entry.label.trim().is_empty()
                || entry.markers.is_empty()
                || entry
                    .markers
                    .iter()
                    .any(|v| v.as_deref().unwrap_or_default().trim().is_empty())
            {
                return Err(Error::ClientPolicy(format!(
                    "{ALLOW} entry {i}: whitelist requires a non-empty originator and at least one non-empty ua_contains (double-factor AND; otherwise the rule never matches)"
                )));
            }
        }
    }
    if let Some(raw) = &changes.codex_cli_only_engine_fingerprint_signals {
        for (i, entry) in entries::<true>(raw, SIGNALS)?.into_iter().enumerate() {
            let entry = entry.unwrap_or_default();
            if !matches!(
                entry.label.as_str(),
                "header_prefix" | "header_exact" | "body_path"
            ) {
                return Err(Error::ClientPolicy(format!(
                    "{SIGNALS} entry {i}: type must be one of header_exact/header_prefix/body_path"
                )));
            }
            if !entry.markers.iter().flatten().any(|v| !v.trim().is_empty()) {
                return Err(Error::ClientPolicy(format!(
                    "{SIGNALS} entry {i}: match must contain at least one non-empty value"
                )));
            }
        }
    }
    Ok(())
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Map<String, Value>,
    changes: &Changes,
) -> Result<Vec<&'static str>, Error> {
    validate(changes)?;
    // The upstream pointer field always persists its resolved value on a settings save.
    let app_server = changes
        .codex_cli_only_allow_app_server_clients
        .unwrap_or(before[APP_SERVER] == true);
    let mut fields = Vec::new();
    for (key, value) in [
        (MIN, changes.min_codex_version.as_deref()),
        (MAX, changes.max_codex_version.as_deref()),
        (DENY, changes.codex_cli_only_blacklist.as_deref()),
        (ALLOW, changes.codex_cli_only_whitelist.as_deref()),
        (APP_SERVER, Some(if app_server { "true" } else { "false" })),
        (
            SIGNALS,
            changes.codex_cli_only_engine_fingerprint_signals.as_deref(),
        ),
    ] {
        if let Some(raw) = value.map(str::trim) {
            sqlx::query("INSERT INTO codex_client_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
                .bind(key).bind(raw).execute(&mut *db).await?;
            if before[key] != visible(key, raw) {
                fields.push(key);
            }
        }
    }
    Ok(fields)
}
