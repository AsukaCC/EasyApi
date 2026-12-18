//! Version negotiation for the Codex models manifest.
mod sync;

use super::{Changes, Error, Json, State, Store, Value, json, ok};
use regex::Regex;
use serde::Serialize;
use sqlx::SqliteConnection;
use std::sync::LazyLock;

const MANUAL: &str = "openai_codex_client_version";
const SYNCED: &str = "openai_codex_client_version_synced";
const AUTO: &str = "openai_codex_version_auto_sync_enabled";
pub(crate) const DEFAULT: &str = "0.157.1";
pub(crate) const MANIFEST_AGENT: &str = concat!("EasyApi/", env!("CARGO_PKG_VERSION"));
const MINIMUM: &str = "0.144.0";

fn normalized(raw: &str) -> Option<&str> {
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[0-9]+(?:\.[0-9]+){1,3}(?:-[0-9A-Za-z.]+)?$").unwrap());
    let raw = raw.trim();
    (raw.len() <= 64 && VERSION.is_match(raw)).then_some(raw)
}

fn components(version: &str) -> [i64; 3] {
    let mut parts = version.split('.');
    std::array::from_fn(|_| parts.next().and_then(|part| part.parse().ok()).unwrap_or(0))
}

pub(crate) fn accepted(raw: &str) -> Option<&str> {
    normalized(raw).filter(|v| components(v) >= components(MINIMUM))
}

#[derive(Serialize)]
pub(crate) struct Settings {
    #[serde(rename = "openai_codex_client_version")]
    manual: String,
    #[serde(rename = "openai_codex_client_version_synced")]
    synced: String,
    #[serde(rename = "openai_codex_version_auto_sync_enabled")]
    auto: bool,
    #[serde(skip)]
    synced_at: Option<i64>,
}

impl Store {
    pub const CODEX_VERSION_KEYS: [&'static str; 3] = [MANUAL, SYNCED, AUTO];
}

impl Settings {
    pub(crate) fn effective(&self) -> (&str, &'static str) {
        if let Some(version) = accepted(&self.manual) {
            (version, "manual_override")
        } else if let Some(version) = accepted(&self.synced) {
            (version, "auto_sync")
        } else {
            (DEFAULT, "builtin_default")
        }
    }
}

pub(crate) async fn read(db: &mut SqliteConnection) -> Result<Settings, sqlx::Error> {
    let mut settings = Settings {
        manual: String::new(),
        synced: String::new(),
        auto: true,
        synced_at: None,
    };
    let rows: Vec<(String, String, Option<i64>)> =
        sqlx::query_as("SELECT name,value,synced_at FROM codex_version_settings")
            .fetch_all(db)
            .await?;
    for (key, raw, stamp) in rows {
        let value = raw.trim();
        // Invalid legacy text can contain arbitrary data. Expose only a fixed marker.
        let display = || {
            if value.is_empty() {
                ""
            } else {
                normalized(value).unwrap_or("[invalid]")
            }
            .to_owned()
        };
        match key.as_str() {
            MANUAL => settings.manual = display(),
            SYNCED => {
                settings.synced = display();
                settings.synced_at = stamp;
            }
            AUTO => settings.auto = value.is_empty() || value == "true",
            _ => {}
        }
    }
    Ok(settings)
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Settings,
    changes: &Changes,
) -> Result<Vec<&'static str>, Error> {
    let manual = changes
        .openai_codex_client_version
        .as_deref()
        .map(str::trim);
    if let Some(v) = manual.filter(|v| !v.is_empty()) {
        if normalized(v).is_none() {
            return Err(Error::ClientVersion(
                "openai_codex_client_version must be empty or a valid version (e.g. 0.157.1)",
            ));
        }
        if accepted(v).is_none() {
            return Err(Error::ClientVersion(
                "openai_codex_client_version must be valid and meet the minimum supported version",
            ));
        }
    }
    let auto = changes.openai_codex_version_auto_sync_enabled;
    let mut fields = Vec::new();
    for (key, value) in [
        (MANUAL, manual.filter(|v| *v != before.manual)),
        (
            AUTO,
            auto.filter(|v| *v != before.auto)
                .map(|v| if v { "true" } else { "false" }),
        ),
    ] {
        if let Some(value) = value {
            sqlx::query("INSERT INTO codex_version_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
                .bind(key).bind(value).execute(&mut *db).await?;
            fields.push(key);
        }
    }
    Ok(fields)
}

pub(super) async fn diagnostics(
    _: crate::auth::scoped::AdminReader,
    State(store): State<Store>,
) -> Result<Json<Value>, Error> {
    let settings = read(&mut *store.0.acquire().await?).await?;
    let (version, source) = settings.effective();
    let http2 = &store.8.openai_http2;
    let enabled = matches!(
        http2.protocol(true, None),
        crate::gemini_config::Protocol::OpenAiHttp2
    );
    let mut result = json!({
        "effective_version": version, "version_source": source, "manual_override_version": settings.manual,
        "manual_override_enabled": source == "manual_override", "synced_version": settings.synced,
        "auto_sync_enabled": settings.auto, "builtin_default_version": DEFAULT,
        "minimum_supported_version": MINIMUM, "prerelease_allowed": true,
        "user_agent": MANIFEST_AGENT, "originator": "", "identity_enforcement_enabled": false,
        "responses_beta_header": "", "live_alpha_header": "",
        "proxy_direct_fallback_allowed": store.8.pricing.allow_direct_on_error,
        "openai_http2_enabled": enabled, "openai_http2_proxy_fallback_to_http1": http2.allow_fallback(),
        "tls_fingerprint_enabled": false, "tls_fingerprint_profile_count": 0,
        "protocol_mode": if enabled { "http2" } else { "http1" }, "generated_at": chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
    });
    for (field, value) in [
        ("rejected_manual_override_version", settings.manual),
        ("rejected_synced_version", settings.synced),
    ] {
        if !value.is_empty() && accepted(&value).is_none() {
            result[field] = value.into();
        }
    }
    Ok(ok(result))
}
