//! Monitoring preferences are stored by purpose. Only the metric document owns display thresholds.
mod advanced;
mod aggregation;
mod availability;
mod cleanup;
mod dashboard;
mod drilldown;
mod edits;
mod email;
mod error_detail;
mod evaluator;
mod events;
pub(crate) mod ingress;
mod jobs;
mod panel;
pub(crate) mod system_logs;
mod system_metrics;
mod traffic;
pub(crate) mod ws;
use crate::auth::scoped::ScopedPermission::FullAccess;
pub(super) use panel::Panel;
mod requests;
mod resolution;
mod rules;
mod runtime;
pub(crate) use advanced::{QuotaDefaults, quota_defaults, records_error};

use crate::{
    Store,
    auth::{
        Error,
        scoped::{AdminCredential, ScopedPermission},
    },
};
use axum::{
    Extension, Json, Router,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(super) const MONITORING: &str = "ops_monitoring_enabled";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Advanced,
    Alert,
    Email,
    Metrics,
}
impl Section {
    const fn key(self) -> &'static str {
        match self {
            Self::Advanced => "ops_advanced_settings",
            Self::Alert => "ops_alert_runtime_settings",
            Self::Email => "ops_email_notification_config",
            Self::Metrics => "ops_metric_thresholds",
        }
    }
    fn stored(self, raw: Option<Value>, cleanup: bool) -> Value {
        match self {
            Self::Advanced => json!(advanced::Advanced::stored(raw, cleanup)),
            Self::Alert => json!(runtime::Runtime::stored(raw)),
            Self::Email => json!(email::Email::stored(raw)),
            Self::Metrics => json!(runtime::Metrics::stored(raw)),
        }
    }
}
impl Store {
    pub const OPS_SETTING_KEYS: [&'static str; 9] = [
        MONITORING,
        Section::Advanced.key(),
        Section::Alert.key(),
        Section::Email.key(),
        Section::Metrics.key(),
        panel::REALTIME,
        panel::QUERY_MODE,
        panel::INTERVAL,
        system_logs::CONFIG_KEY,
    ];
}

pub(super) fn routes() -> Router<Store> {
    let mut routes = rules::routes()
        .merge(events::routes())
        .merge(ws::routes())
        .merge(resolution::routes())
        .merge(error_detail::routes())
        .merge(dashboard::routes())
        .route("/api/v1/admin/ops/requests", get(drilldown::list))
        .merge(ingress::routes())
        .merge(system_logs::routes())
        .route("/api/v1/admin/ops/realtime-traffic", get(traffic::read));
    for (path, view) in [
        (
            "/api/v1/admin/ops/account-availability",
            availability::View::Availability,
        ),
        (
            "/api/v1/admin/ops/concurrency",
            availability::View::Accounts,
        ),
        (
            "/api/v1/admin/ops/user-concurrency",
            availability::View::Users,
        ),
    ] {
        routes = routes.route(path, get(availability::read).layer(Extension(view)));
    }
    for (path, section) in [
        ("/api/v1/admin/ops/advanced-settings", Section::Advanced),
        ("/api/v1/admin/ops/runtime/alert", Section::Alert),
        (
            "/api/v1/admin/ops/email-notification/config",
            Section::Email,
        ),
        (
            "/api/v1/admin/ops/settings/metric-thresholds",
            Section::Metrics,
        ),
    ] {
        routes = routes.route(path, get(read).put(update).layer(Extension(section)));
    }
    routes
}

// Go unmarshals a null scalar into an existing struct without changing it.
// Advanced settings read from storage start with deployment defaults. PUTs start at zero.
fn overlay(base: &mut Value, incoming: Value) {
    match (base, incoming) {
        (_, Value::Null) => (),
        (Value::Object(dst), Value::Object(src)) => {
            for (key, value) in src {
                if !value.is_null() {
                    overlay(dst.entry(key).or_insert_with(|| json!({})), value);
                }
            }
        }
        (base, value) => *base = value,
    }
}
fn decode<T: DeserializeOwned>(input: Value) -> Result<T, &'static str> {
    fn clean(v: &mut Value) {
        match v {
            Value::Object(o) => {
                o.retain(|_, v| !v.is_null());
                o.values_mut().for_each(clean);
            }
            Value::Array(a) => a.iter_mut().for_each(clean),
            _ => (),
        }
    }
    let mut v = input;
    if v.is_null() {
        v = json!({});
    }
    if !v.is_object() {
        return Err("Invalid request body");
    }
    clean(&mut v);
    serde_json::from_value(v).map_err(|_| "Invalid request body")
}
fn list<'de, T: Deserialize<'de> + Default, D: Deserializer<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<Option<T>>::deserialize(d)?
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect())
}
fn parse(raw: Option<&str>) -> Option<Value> {
    raw.and_then(|text| serde_json::from_str(text).ok())
}
async fn read_raw(db: &mut SqliteConnection, key: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT value FROM ops_settings WHERE name=?")
        .bind(key)
        .fetch_optional(db)
        .await
}
pub(super) async fn save(
    db: &mut SqliteConnection,
    key: &str,
    raw: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO ops_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
        .bind(key).bind(raw).execute(db).await?;
    Ok(())
}
// Old clients expect thresholds in the alert document. The runtime evaluator
// never used that copy. Keep the response shape without persisting a second value.
async fn for_client(
    db: &mut SqliteConnection,
    section: Section,
    mut cfg: Value,
) -> Result<Value, sqlx::Error> {
    if section == Section::Alert {
        let raw = read_raw(db, Section::Metrics.key()).await?;
        cfg["thresholds"] = json!(runtime::Metrics::stored(parse(raw.as_deref())));
    }
    Ok(cfg)
}

fn disabled() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({"code":404,"reason":"OPS_DISABLED","message":"Ops monitoring is disabled"})),
    )
        .into_response()
}
async fn read(
    State(store): State<Store>,
    Extension(section): Extension<Section>,
    credential: AdminCredential,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    let mut writable = false;
    loop {
        credential
            .actor_on(&mut tx, ScopedPermission::FullAccess)
            .await?;
        if store.8.ops.enabled == Some(false) {
            return Ok(disabled());
        }
        let raw = read_raw(&mut tx, section.key()).await?;
        if raw.is_some() || section == Section::Advanced || writable {
            let cfg = section.stored(
                parse(raw.as_deref()),
                store.8.ops.cleanup.enabled.unwrap_or(true),
            );
            if raw.is_none() && writable {
                save(&mut tx, section.key(), &cfg.to_string()).await?;
            }
            let response = for_client(&mut tx, section, cfg).await?;
            tx.commit().await?;
            return Ok(super::ok(response).into_response());
        }
        // Only an absent first-read default needs a writer. Recheck after obtaining the lock.
        tx.rollback().await?;
        tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        writable = true;
    }
}
async fn update(
    State(store): State<Store>,
    Extension(section): Extension<Section>,
    credential: AdminCredential,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    if let Err(response) = authorize(&store, &credential, &mut tx, FullAccess, true).await? {
        return Ok(response);
    }
    let Ok(Json(input)) = body else {
        return Ok(super::cooldown::bad("Invalid request body"));
    };
    let scoped = input.get("changes").is_some() || input.get("expected").is_some();
    let raw = if scoped || section == Section::Email {
        read_raw(&mut tx, section.key()).await?
    } else {
        None
    };
    let input = if scoped {
        let current = section.stored(
            parse(raw.as_deref()),
            store.8.ops.cleanup.enabled.unwrap_or(true),
        );
        match edits::merge(section, current, input) {
            Ok(Some(next)) => next,
            Ok(None) => {
                return Ok((
                    StatusCode::CONFLICT,
                    Json(json!({
                        "code":409, "reason":"OPS_SETTINGS_CONFLICT",
                        "message":"Monitoring settings changed. Reload before saving."
                    })),
                )
                    .into_response());
            }
            Err(msg) => return Ok(super::cooldown::bad(msg)),
        }
    } else {
        input
    };
    let cfg = match section {
        Section::Advanced => advanced::Advanced::update(input),
        Section::Alert => runtime::Runtime::update(input),
        Section::Metrics => runtime::Metrics::update(input),
        Section::Email => email::Email::stored(parse(raw.as_deref())).update(input),
    };
    let cfg = match cfg {
        Ok(cfg) => cfg,
        Err(msg) => return Ok(super::cooldown::bad(msg)),
    };
    save(&mut tx, section.key(), &cfg.to_string()).await?;
    let response = for_client(&mut tx, section, cfg).await?;
    tx.commit().await?;
    Ok(super::ok(response).into_response())
}

pub(crate) async fn authorize(
    store: &Store,
    credential: &AdminCredential,
    db: &mut SqliteConnection,
    permission: ScopedPermission,
    write: bool,
) -> Result<Result<String, Response>, Error> {
    let actor = credential.actor_on(db, permission).await?;
    if write && !crate::admin_compliance::accepted_on(db, &actor).await? {
        return Ok(Err(crate::admin_compliance::locked()));
    }
    if store.8.ops.enabled == Some(false) {
        return Ok(Err(disabled()));
    }
    Ok(Ok(actor))
}

fn internal() -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"code":500,"message":"internal error"})),
    )
        .into_response()
}
fn parse_id(id: &str) -> Option<String> {
    uuid::Uuid::parse_str(id.trim()).ok().map(|v| v.to_string())
}
