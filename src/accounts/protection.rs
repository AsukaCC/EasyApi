//! Administrator operations on an account's persisted protection state.
use super::{Error, Result, Store, dto::Object, list};
use crate::{
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    Router,
    body::Bytes,
    extract::{Path, RawQuery, State, rejection::BytesRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) mod legacy;
mod preview;
mod repo;

#[derive(Clone, Copy)]
pub(crate) enum Check {
    Observe,
    Enforce,
}

impl Check {
    pub(super) fn effective(platform: &str, kind: &str, extra: &Object) -> Option<Self> {
        if platform != "openai" {
            return None;
        }
        let marker = extra.get("anti_degrade").unwrap_or(&Value::Null);
        match extra.get(INTEGRITY_MODE).and_then(Value::as_str) {
            Some("off") => None,
            Some("observe") => Some(Self::Observe),
            Some("enforce") => Some(Self::Enforce),
            _ if marker["enabled"] == true
                && marker["mode"] == "mode1"
                && matches!(integer(&marker["policy_version"]), Some(2 | 3)) =>
            {
                Some(Self::Enforce)
            }
            _ if matches!(kind, "oauth" | "setup-token") && enabled(extra) => Some(Self::Observe),
            _ => None,
        }
    }
}

pub(super) const INTEGRITY_MODE: &str = "request_integrity_mode";

pub(super) fn validate_integrity(extra: Option<&Object>) -> std::result::Result<(), &'static str> {
    match extra.and_then(|fields| fields.get(INTEGRITY_MODE)) {
        None | Some(Value::Null) => Ok(()),
        Some(value) if matches!(value.as_str(), Some("off" | "observe" | "enforce")) => Ok(()),
        _ => Err("请求完整性模式必须为关闭、仅观察或严格拦截"),
    }
}

pub(super) fn invalid_integrity(message: &'static str) -> Error {
    Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "REQUEST_INTEGRITY_INVALID",
        message,
    )
}

pub(crate) const BATCH: &str = "/api/v1/admin/accounts/anti-degrade/enable-batch";
pub(crate) const STRATEGIES: &str = "/api/v1/admin/accounts/anti-degrade/strategies";
pub(crate) const SET: &str = "/api/v1/admin/accounts/{id}/anti-degrade";
pub(crate) const APPLY: &str = "/api/v1/admin/accounts/{id}/anti-degrade/apply";
pub(crate) const REVERT: &str = "/api/v1/admin/accounts/{id}/anti-degrade/revert";
pub(crate) const INTEGRITY: &str = "/api/v1/admin/accounts/{id}/anti-degrade/integrity";
const CONFIRM: &str = "关闭防降智模式需要管理员明确确认";
const BAD_SNAPSHOT: Error =
    Error::ProxyFailure(StatusCode::INTERNAL_SERVER_ERROR, "", "internal error");

pub(super) fn router() -> Router<Store> {
    Router::new()
        .route(BATCH, post(batch))
        .route(STRATEGIES, get(strategies))
        .route(SET, get(preview::handle).put(set))
        .route(APPLY, post(apply_strategy))
        .route(REVERT, post(revert))
        .route(INTEGRITY, put(integrity))
}

// Fixed upstream admin display records (EasySub2api 385a7400, MIT).
static CATALOG: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("protection/strategies.json"))
        .expect("embedded strategy registry")
});

fn profile(mode: &str) -> Option<&'static Value> {
    CATALOG["strategies"]
        .as_array()?
        .iter()
        .find(|p| p["id"] == mode)
}

fn requested_mode(query: Option<&str>) -> std::borrow::Cow<'_, str> {
    form_urlencoded::parse(query.unwrap_or_default().as_bytes())
        .find(|(key, _)| key == "mode")
        .map(|(_, value)| value)
        .unwrap_or_default()
}

fn selected_profile(mode: &str) -> Result<&'static Value> {
    profile(if mode.is_empty() { "legacy" } else { mode }).ok_or(Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "UNKNOWN_PROTECTION_STRATEGY",
        "未知的账号保护策略",
    ))
}

async fn apply_strategy(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
) -> Reply {
    let mut tx = writer(&store, &actor).await?;
    let id = id.trim();
    if id.is_empty() {
        return Err(Error::Bad("Invalid account ID").into());
    }
    // The upstream transition loads the target before planning even an unknown mode.
    let row = repo::load(&mut tx, id).await?;
    let mode = requested_mode(query.as_deref());
    let desired = selected_profile(&mode)?;
    let fields = super::crypto::open(&store.1, id, &row.envelope)?;
    let extra = fields.extra.unwrap_or_default();
    let target = desired["id"].as_str().expect("strategy id");
    if target == "native_baseline" {
        // Only the existing, explicitly confirmed revert endpoint can remove a snapshot.
        return Err(
            Error::ProxyFailure(StatusCode::INTERNAL_SERVER_ERROR, "", "internal error").into(),
        );
    }
    if let Some(reason) = preview::eligibility_issue(&row, &extra, desired) {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "PROTECTION_NOT_ELIGIBLE",
            reason,
        )
        .into());
    }
    let marker = extra.get("anti_degrade").unwrap_or(&Value::Null);
    let saved = marker["mode"]
        .as_str()
        .filter(|m| !m.is_empty())
        .unwrap_or("mode1");
    let same = marker["enabled"] == true && saved == target;
    if !same {
        return Err(STRATEGY_UNAVAILABLE.into());
    }
    if target == "mode1" {
        if let Some((reason, _)) = preview::mode1_problem(&extra) {
            return Err(
                Error::ProxyFailure(StatusCode::BAD_REQUEST, "MODE1_NOT_ELIGIBLE", reason).into(),
            );
        }
        if integer(&marker["policy_version"]) == Some(2) {
            return Err(STRATEGY_UNAVAILABLE.into());
        }
    }
    let result = list::detail(&mut tx, &store, id).await?;
    tx.commit().await.map_err(Error::from)?;
    let mut response = proxies::success(result);
    response.extensions_mut().insert(Audit(
        [("mode".into(), Value::String(mode.into_owned()))]
            .into_iter()
            .collect(),
    ));
    Ok(response)
}

const STRATEGY_UNAVAILABLE: Error = Error::ProxyFailure(
    StatusCode::NOT_IMPLEMENTED,
    "PROTECTION_STRATEGY_UNAVAILABLE",
    "This account requires a protection strategy unavailable on this server",
);

async fn strategies(State(store): State<Store>, actor: AdminCredential) -> Reply {
    let mut db = store.0.acquire().await.map_err(Error::from)?;
    actor
        .actor_on(&mut db, ScopedPermission::FullAccess)
        .await?;
    Ok(proxies::success(CATALOG.clone()))
}

fn enabled(extra: &Object) -> bool {
    extra
        .get("anti_degradation")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            extra
                .get("anti_degrade")
                .is_some_and(|marker| marker["enabled"] == true)
        })
}

// Accept integer-valued JSON numbers in older snapshots, including "16.0" encoded as a number.
fn integer(value: &Value) -> Option<i64> {
    if let Some(n) = value.as_i64() {
        return Some(n);
    }
    let n = value.as_f64()?;
    // Fixed Go snapshots decode non-integer JSON syntax through float64.
    // Bound the conversion before the cast (i64::MAX rounds up in float64).
    (n.fract() == 0.0 && (i64::MIN as f64..-(i64::MIN as f64)).contains(&n)).then_some(n as i64)
}

pub(super) fn project(extra: Option<&Object>, row: &mut Value) {
    let active = extra.is_some_and(enabled);
    let marker = extra
        .and_then(|e| e.get("anti_degrade"))
        .unwrap_or(&Value::Null);
    let version = integer(&marker["policy_version"]).unwrap_or(0);
    let mode = marker["mode"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("mode2");
    let scope = if !active {
        "disabled"
    } else if marker["enabled"] == true && mode == "mode1" && matches!(version, 2 | 3) {
        "codex_v3"
    } else if extra
        .and_then(|e| e.get("protection_scope"))
        .and_then(Value::as_str)
        == Some("generic_v1")
    {
        "generic_v1"
    } else {
        "legacy"
    };
    row["anti_degradation"] = active.into();
    row["protection_scope"] = scope.into();
    row["protection_mode"] = if active { mode } else { "disabled" }.into();
    row["protection_policy_version"] = version.into();
}

pub(super) fn needs_specialized_policy(platform: &str, kind: &str, extra: Option<&Object>) -> bool {
    matches!(platform, "openai" | "anthropic")
        && matches!(kind, "oauth" | "setup-token")
        && !extra
            .and_then(|e| e.get("proxy_mode"))
            .is_some_and(|v| v == "random")
}

pub(super) fn enable_generic(extra: &mut Object, concurrency: i64) -> i64 {
    let cap = if concurrency > 0 { concurrency } else { 16 };
    let stamp = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    extra.insert("anti_degradation".into(), true.into());
    extra.insert("protection_scope".into(), "generic_v1".into());
    extra.insert(
        "anti_degrade".into(),
        json!({
            "enabled": true, "mode": "generic", "max_concurrency": cap,
            "prev": {"concurrency": concurrency}, "applied_at": stamp
        }),
    );
    cap
}

// A new independent account must never adopt a caller's rollback snapshot.
// Snapshot restoration during historical migration uses the import path.
pub(super) fn prepare_new(
    platform: &str,
    kind: &str,
    extra: &mut Option<Object>,
    concurrency: i64,
) -> Result<i64> {
    validate_integrity(extra.as_ref()).map_err(invalid_integrity)?;
    if let Some(fields) = extra.as_mut() {
        for key in [
            "anti_degrade",
            "anti_degradation",
            "protection_scope",
            "codex_fingerprint_seed",
        ] {
            fields.remove(key);
        }
    }
    if needs_specialized_policy(platform, kind, extra.as_ref()) {
        return Ok(concurrency);
    }
    Ok(enable_generic(
        extra.get_or_insert_with(Object::new),
        concurrency,
    ))
}

// These markers describe only the persisted account concurrency limit. Other
// protection policies retain their own transport and eligibility checks.
pub(super) fn native_concurrency(extra: &Object) -> bool {
    extra.get("anti_degrade").is_some_and(|m| {
        m["mode"] == "generic" && m["enabled"] == true && m.get("policy_version").is_none()
    }) && extra
        .get("protection_scope")
        .is_some_and(|s| s == "generic_v1")
        && enabled(extra)
}

// For native forwarding these fields only mirror the database concurrency
// already enforced by the scheduler. Keep other transport-specific settings.
pub(super) fn omit_concurrency_metadata(extra: &mut Object) {
    if native_concurrency(extra)
        || (extra.get("anti_degradation") == Some(&Value::Bool(false))
            && !extra.contains_key("anti_degrade"))
    {
        for key in ["anti_degradation", "protection_scope", "anti_degrade"] {
            extra.remove(key);
        }
    }
}

pub(super) fn effective_concurrency(extra: Option<&Object>, value: i64) -> i64 {
    let Some(extra) = extra.filter(|extra| enabled(extra) && value <= 0) else {
        return value;
    };
    let mode = extra
        .get("anti_degrade")
        .and_then(|marker| marker["mode"].as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("mode1");
    profile(mode)
        .and_then(|p| p["max_concurrency"].as_i64())
        .filter(|cap| *cap > 0)
        .unwrap_or(16)
}

pub(super) fn sync_cap(extra: Option<&mut Object>, value: i64) -> i64 {
    let cap = effective_concurrency(extra.as_deref(), value);
    if let Some(marker) = extra
        .filter(|extra| enabled(extra))
        .and_then(|extra| extra.get_mut("anti_degrade"))
        .and_then(Value::as_object_mut)
    {
        marker.insert("max_concurrency".into(), cap.into());
    }
    cap
}

const SNAPSHOT_KEYS: [&str; 5] = [
    "codex_fingerprint_mode",
    "enable_tls_fingerprint",
    "tls_fingerprint_builtin",
    "tls_fingerprint_profile_id",
    "proxy_mode",
];

fn versioned(marker: &Value) -> bool {
    marker["enabled"] != false
        && marker["mode"] != "mode2"
        && marker.get("policy_version").is_some()
}

// A normal edit merges into the current encrypted record. Drop stale copies of
// fields owned by the protection endpoints before validating the remaining patch.
pub(super) fn discard_managed_edit(saved: Option<&Object>, incoming: &mut Object) {
    for key in [
        "anti_degradation",
        "anti_degrade",
        "protection_scope",
        "codex_fingerprint_seed",
    ] {
        incoming.remove(key);
    }
    let marker = saved
        .and_then(|extra| extra.get("anti_degrade"))
        .unwrap_or(&Value::Null);
    let saved_mode = marker["mode"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("mode1");
    if versioned(marker)
        || (marker["enabled"] == true
            && profile(saved_mode).is_some_and(|p| p["apply_supported"] == true))
    {
        for key in SNAPSHOT_KEYS {
            incoming.remove(key);
        }
    }
}

fn restore(extra: &mut Object) -> Result<()> {
    let marker = extra.get("anti_degrade").unwrap_or(&Value::Null);
    let versioned = versioned(marker);
    let prev = marker["prev"].as_object();
    if versioned && prev.is_none()
        || prev
            .and_then(|p| p.get("concurrency"))
            .is_some_and(|v| integer(v).is_none())
    {
        return Err(BAD_SNAPSHOT);
    }
    // Only restore fields owned by the fixed upstream snapshot. Concurrency may have
    // been edited since the snapshot, so it stays at its current database value.
    let prev = prev.cloned().unwrap_or_default();
    for key in SNAPSHOT_KEYS {
        match prev.get(key) {
            Some(Value::Null) => {
                extra.remove(key);
            }
            Some(saved) => {
                extra.insert(key.into(), saved.clone());
            }
            None if versioned => {
                extra.remove(key);
            }
            None => {}
        }
    }
    extra.remove("anti_degrade");
    extra.insert("anti_degradation".into(), false.into());
    extra.insert("protection_scope".into(), "disabled".into());
    Ok(())
}

#[derive(Deserialize)]
struct Toggle {
    enabled: bool,
    #[serde(default)]
    confirm_disable: Option<bool>,
}
#[derive(Deserialize)]
struct Confirmation {
    confirm_disable: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Off,
    Observe,
    Enforce,
}
#[derive(Deserialize)]
struct Integrity {
    mode: Mode,
}

#[derive(Clone)]
pub(crate) struct Audit(pub Object);

enum Operation {
    Toggle { enabled: bool, confirm: bool },
    Integrity(Mode),
}
type Body = std::result::Result<Bytes, BytesRejection>;
type Reply = axum::response::Result<Response>;

async fn set(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    body: Body,
) -> Reply {
    apply(store, actor, id, body, |bytes| {
        let toggle: Toggle =
            serde_json::from_slice(bytes).map_err(|_| Error::Bad("Invalid protection request"))?;
        Ok(Operation::Toggle {
            enabled: toggle.enabled,
            confirm: toggle.confirm_disable.unwrap_or(false),
        })
    })
    .await
}
async fn revert(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    body: Body,
) -> Reply {
    apply(store, actor, id, body, |bytes| {
        if !serde_json::from_slice::<Confirmation>(bytes).is_ok_and(|c| c.confirm_disable) {
            return Err(Error::Bad(CONFIRM));
        }
        Ok(Operation::Toggle {
            enabled: false,
            confirm: true,
        })
    })
    .await
}
async fn integrity(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    body: Body,
) -> Reply {
    apply(store, actor, id, body, |bytes| {
        let input: Integrity =
            serde_json::from_slice(bytes).map_err(|_| Error::Bad("Invalid integrity mode"))?;
        Ok(Operation::Integrity(input.mode))
    })
    .await
}

pub(super) async fn writer(
    store: &Store,
    actor: &AdminCredential,
) -> axum::response::Result<sqlx::Transaction<'static, sqlx::Sqlite>> {
    Ok(
        super::write_access(store, actor, ScopedPermission::FullAccess)
            .await?
            .0,
    )
}

async fn batch(State(store): State<Store>, actor: AdminCredential, body: Body) -> Reply {
    #[derive(Deserialize)]
    struct Batch {
        account_ids: Vec<String>,
    }
    // The source commits each account independently and returns one result per distinct ID.
    let mut tx = writer(&store, &actor).await?;
    let input = serde_json::from_slice::<Batch>(&proxies::body_bytes(body)?)
        .ok()
        .filter(|b| {
            (1..=500).contains(&b.account_ids.len())
                && b.account_ids.iter().all(|id| !id.is_empty())
        })
        .ok_or(Error::Bad("Select 1–500 valid account IDs"))?;
    let count = input.account_ids.len();
    let mut unique = std::collections::HashSet::new();
    let mut ids = input
        .account_ids
        .into_iter()
        .filter(|id| unique.insert(id.clone()))
        .peekable();
    let mut successes = Vec::new();
    let mut failures = Object::new();
    while let Some(id) = ids.next() {
        match repo::change(
            &mut tx,
            &store,
            &id,
            Operation::Toggle {
                enabled: true,
                confirm: false,
            },
        )
        .await
        {
            Ok(()) => {
                tx.commit().await.map_err(Error::from)?;
                successes.push(id);
            }
            Err(error) => {
                tx.rollback().await.map_err(Error::from)?;
                let message = match error {
                    Error::AccountNotFound => "account not found",
                    Error::ProxyFailure(_, _, message) | Error::Bad(message) => message,
                    _ => "Account or proxy storage unavailable",
                };
                failures.insert(id, message.into());
            }
        }
        if ids.peek().is_none() {
            break;
        }
        tx = writer(&store, &actor).await?;
    }
    let mut response = proxies::success(json!({"success_ids":successes,"failures":failures}));
    response.extensions_mut().insert(Audit(
        [
            ("enabled".into(), true.into()),
            ("requested_count".into(), count.into()),
        ]
        .into_iter()
        .collect(),
    ));
    Ok(response)
}

async fn apply(
    store: Store,
    actor: AdminCredential,
    id: String,
    body: Body,
    parse: impl FnOnce(&[u8]) -> Result<Operation>,
) -> Reply {
    let mut tx = writer(&store, &actor).await?;
    let id = id.trim();
    if id.is_empty() {
        return Err(Error::Bad("Invalid account ID").into());
    }
    let op = parse(&proxies::body_bytes(body)?)?;
    let audit = match &op {
        Operation::Toggle { enabled, confirm } => Some(Audit(
            [
                ("enabled".to_owned(), Value::Bool(*enabled)),
                ("confirm".to_owned(), Value::Bool(*confirm)),
            ]
            .into_iter()
            .collect(),
        )),
        Operation::Integrity(_) => None,
    };
    let change: Result<Response> = async {
        if matches!(
            op,
            Operation::Toggle {
                enabled: false,
                confirm: false
            }
        ) {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "PROTECTION_CONFIRM_REQUIRED",
                CONFIRM,
            ));
        }
        repo::change(&mut tx, &store, id, op).await?;
        let result = list::detail(&mut tx, &store, id).await?;
        tx.commit().await?;
        Ok(proxies::success(result))
    }
    .await;
    let mut response = change.into_response();
    if let Some(audit) = audit {
        response.extensions_mut().insert(audit);
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imported_caps_follow_the_saved_switch_and_keep_the_revert_snapshot() {
        let mut data = json!({"anti_degrade":{"enabled":true,"mode":"low_concurrency","prev":{"concurrency":0}}});
        let extra = data.as_object_mut().unwrap();
        assert_eq!(sync_cap(Some(extra), -1), 4);
        assert_eq!(extra["anti_degrade"]["max_concurrency"], 4);
        assert_eq!(sync_cap(Some(extra), 21), 21);
        assert_eq!(extra["anti_degrade"]["max_concurrency"], 21);
        assert_eq!(extra["anti_degrade"]["prev"]["concurrency"], 0);
        extra.insert("anti_degradation".into(), false.into());
        assert_eq!(sync_cap(Some(extra), 0), 0);
        assert_eq!(extra["anti_degrade"]["max_concurrency"], 21);
    }

    #[test]
    fn sparse_and_versioned_snapshots_restore_different_sets_of_fields() {
        let mut data = json!({"anti_degradation":true,"proxy_mode":"existing","enable_tls_fingerprint":true,
            "anti_degrade":{"enabled":true,"mode":"legacy","prev":{"enable_tls_fingerprint":null,"concurrency":8.0}}});
        let extra = data.as_object_mut().unwrap();
        restore(extra).ok().unwrap();
        assert_eq!(extra["proxy_mode"], "existing");
        assert!(!extra.contains_key("enable_tls_fingerprint"));
        extra.insert(
            "anti_degrade".into(),
            json!({"enabled":true,"policy_version":3}),
        );
        let before = extra.clone();
        assert!(restore(extra).is_err());
        assert_eq!(*extra, before);
        extra.insert(
            "anti_degrade".into(),
            json!({"enabled":true,"policy_version":3,"prev":{}}),
        );
        restore(extra).ok().unwrap();
        assert!(!extra.contains_key("proxy_mode"));
    }
}
