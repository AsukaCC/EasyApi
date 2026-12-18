use super::super::{authorize, decode, read_raw, save};
use super::{
    AdminCredential, Error, IntoResponse, Json, JsonRejection, Response, State, Store, Value, bad,
    ok,
};
use crate::auth::scoped::ScopedPermission::FullAccess;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, json};

pub(in crate::settings::ops) const KEY: &str = "ops_runtime_log_config";
#[derive(Default, Clone, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Config {
    pub level: String,
    pub persist_access_logs: bool,
    pub enable_sampling: bool,
    pub sampling_initial: i64,
    pub sampling_thereafter: i64,
    pub caller: bool,
    pub stacktrace_level: String,
    pub retention_days: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    source: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    updated_at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    updated_by_user_id: String,
    #[serde(skip_serializing_if = "Map::is_empty")]
    extra: Map<String, Value>,
}
impl Config {
    pub(super) fn baseline(deploy: &crate::gemini_config::Deployment) -> Self {
        let log = &deploy.log;
        Self {
            level: log.level.clone(),
            caller: log.caller,
            stacktrace_level: log.stacktrace_level.clone(),
            enable_sampling: log.sampling.enabled,
            sampling_initial: log.sampling.initial,
            sampling_thereafter: log.sampling.thereafter,
            retention_days: deploy
                .ops
                .cleanup
                .system_log_retention_days
                .filter(|&n| n > 0)
                .unwrap_or(30),
            ..Self::default()
        }
    }
    fn normalize(&mut self, base: &Self) {
        for (value, default) in [
            (&mut self.level, &base.level),
            (&mut self.stacktrace_level, &base.stacktrace_level),
        ] {
            *value = value.trim().to_ascii_lowercase();
            if value.is_empty() {
                value.clone_from(default);
            }
        }
        for (value, default) in [
            (&mut self.sampling_initial, base.sampling_initial),
            (&mut self.sampling_thereafter, base.sampling_thereafter),
            (&mut self.retention_days, base.retention_days),
        ] {
            if *value <= 0 {
                *value = default;
            }
        }
    }
    fn sanitize_extra(&mut self) {
        let mut extra = Value::Object(std::mem::take(&mut self.extra));
        crate::ops_log_redact::redact_extra(&mut extra);
        if let Value::Object(map) = extra {
            self.extra = map;
        }
    }
    fn validate(&self) -> Result<(), &'static str> {
        if !matches!(self.level.as_str(), "debug" | "info" | "warn" | "error") {
            return Err("level must be one of: debug/info/warn/error");
        }
        if !matches!(self.stacktrace_level.as_str(), "none" | "error" | "fatal") {
            return Err("stacktrace_level must be one of: none/error/fatal");
        }
        if self.sampling_initial <= 0 {
            return Err("sampling_initial must be positive");
        }
        if self.sampling_thereafter <= 0 {
            return Err("sampling_thereafter must be positive");
        }
        if !(1..=3650).contains(&self.retention_days) {
            return Err("retention_days must be between 1 and 3650");
        }
        Ok(())
    }
    fn stored(raw: Option<&str>, base: &Self) -> Self {
        let Some(mut cfg) = raw
            .and_then(|s| serde_json::from_str(s).ok())
            .and_then(|v| decode::<Self>(v).ok())
        else {
            return base.clone();
        };
        cfg.normalize(base);
        cfg
    }
    fn audit(&self) -> Value {
        // Only typed operational fields are intended for the indexed change history.
        let level = match self.level.as_str() {
            "debug" | "info" | "warn" | "error" => &self.level,
            _ => "[invalid]",
        };
        let stack = match self.stacktrace_level.as_str() {
            "none" | "error" | "fatal" => &self.stacktrace_level,
            _ => "[invalid]",
        };
        json!({"level":level,"caller":self.caller,"stacktrace_level":stack,
            "enable_sampling":self.enable_sampling,"sampling_initial":self.sampling_initial,"sampling_thereafter":self.sampling_thereafter,
            "persist_access_logs":self.persist_access_logs,"retention_days":self.retention_days})
    }
}

#[cfg(feature = "legacy-postgres")]
pub fn project_legacy_logging(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    // Retain malformed-setting fallback behavior without archiving unparsed text.
    let Some(mut cfg) = serde_json::from_str(raw)
        .ok()
        .and_then(|v| decode::<Config>(v).ok())
    else {
        return "[redacted]".into();
    };
    cfg.sanitize_extra();
    for (field, allowed) in [
        (&mut cfg.level, &["debug", "info", "warn", "error"][..]),
        (&mut cfg.stacktrace_level, &["none", "error", "fatal"][..]),
    ] {
        if !field.trim().is_empty()
            && !allowed.contains(&field.trim().to_ascii_lowercase().as_str())
        {
            *field = "[invalid]".into();
        }
    }
    cfg.source = crate::monitor_sample(&cfg.source);
    if !cfg.updated_at.is_empty() && DateTime::parse_from_rfc3339(&cfg.updated_at).is_err() {
        cfg.updated_at = crate::monitor_sample(&cfg.updated_at);
    }
    cfg.updated_by_user_id = crate::ops_log_redact::field("operator_id", &cfg.updated_by_user_id);
    json!(cfg).to_string()
}

pub(in crate::settings::ops) fn retention_days(store: &Store, raw: Option<&str>) -> i64 {
    let base = Config::baseline(&store.8);
    let days = Config::stored(raw, &base).retention_days;
    if (1..=3650).contains(&days) {
        days
    } else {
        base.retention_days
    }
}

enum Change {
    Reset,
    Update(Result<Config, &'static str>),
}

pub(super) async fn read(
    State(store): State<Store>,
    credential: AdminCredential,
) -> Result<Response, Error> {
    let base = Config::baseline(&store.8);
    let mut tx = store.0.begin().await?;
    let mut writable = false;
    loop {
        if let Err(response) = authorize(&store, &credential, &mut tx, FullAccess, false).await? {
            return Ok(response);
        }
        let raw = read_raw(&mut tx, KEY).await?;
        if writable || raw.is_some() {
            let cfg = Config::stored(raw.as_deref(), &base);
            if raw.is_none() {
                save(&mut tx, KEY, &json!(cfg).to_string()).await?;
            }
            tx.commit().await?;
            return Ok(ok(json!(cfg)).into_response());
        }
        tx.rollback().await?;
        tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        writable = true;
    }
}

pub(super) async fn update(
    State(store): State<Store>,
    credential: AdminCredential,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Error> {
    change(
        store,
        credential,
        Change::Update(
            body.map_err(|_| "Invalid request body")
                .and_then(|Json(v)| decode(v)),
        ),
    )
    .await
}
pub(super) async fn reset(
    State(store): State<Store>,
    credential: AdminCredential,
) -> Result<Response, Error> {
    change(store, credential, Change::Reset).await
}
async fn change(
    store: Store,
    credential: AdminCredential,
    input: Change,
) -> Result<Response, Error> {
    // Once accepted, cancellation cannot split the database commit from application.
    tokio::spawn(apply_change(store, credential, input))
        .await
        .map_err(|_| Error::Unavailable)?
}
async fn apply_change(
    store: Store,
    credential: AdminCredential,
    input: Change,
) -> Result<Response, Error> {
    let sink = &store.2.system_logs;
    let _serial = sink.updates.lock().await;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = match authorize(&store, &credential, &mut tx, FullAccess, true).await? {
        Ok(actor) => actor,
        Err(r) => return Ok(r),
    };
    let base = Config::baseline(&store.8);
    let reset = matches!(input, Change::Reset);
    let mut next = match input {
        Change::Update(Err(e)) => return Ok(bad(e)),
        Change::Update(Ok(cfg)) => cfg,
        Change::Reset => base.clone(),
    };
    let old = Config::stored(read_raw(&mut tx, KEY).await?.as_deref(), &base);
    next.normalize(&base);
    next.sanitize_extra();
    let audit = |action: &str, next: &Config, reason: Option<&str>| {
        let mut fields = json!({"operator_id":actor,"action":action,"old":old.audit().to_string(),"new":next.audit().to_string()});
        if let Some(reason) = reason {
            fields["reason"] = json!(reason)
        }
        sink.emit_config_change(fields, reason.is_some());
    };
    if let Err(message) = next.validate() {
        audit("failed", &next, Some(message));
        return Ok(bad(message));
    }
    next.source = if reset { "baseline" } else { "runtime_setting" }.into();
    next.updated_at = DateTime::<Utc>::from(std::time::SystemTime::now())
        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
    next.updated_by_user_id = actor.clone();
    let saved = if reset {
        sqlx::query("DELETE FROM ops_settings WHERE name=?")
            .bind(KEY)
            .execute(&mut *tx)
            .await
            .map(|_| ())
    } else {
        save(&mut tx, KEY, &json!(next).to_string()).await
    };
    if saved.is_err() || tx.commit().await.is_err() {
        audit("failed", &next, Some("persist_failed"));
        return Ok(bad("Failed to persist runtime log config"));
    }
    sink.configure(&next);
    audit(if reset { "reset" } else { "updated" }, &next, None);
    Ok(ok(json!(next)).into_response())
}
impl Store {
    pub async fn initialize_runtime_logging(&self) -> Result<(), sqlx::Error> {
        let sink = &self.2.system_logs;
        let _serial = sink.updates.lock().await;
        let base = Config::baseline(&self.8);
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let raw = read_raw(&mut tx, KEY).await?;
        if raw.is_none() {
            save(&mut tx, KEY, &json!(base).to_string()).await?;
        }
        tx.commit().await?;
        let cfg = Config::stored(raw.as_deref(), &base);
        sink.configure(&cfg);
        Ok(())
    }
    pub async fn run_log_settings_refresh(&self) {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let sink = &self.2.system_logs;
            let _serial = sink.updates.lock().await;
            let Ok(mut db) = self.0.acquire().await else {
                continue;
            };
            let Ok(raw) = read_raw(&mut db, KEY).await else {
                continue;
            };
            let enabled = raw
                .as_deref()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .and_then(|v| v["persist_access_logs"].as_bool())
                .unwrap_or(false);
            sink.output
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .persist_access(enabled);
        }
    }
}
