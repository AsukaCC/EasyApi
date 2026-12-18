//! Version checks and rollback candidates used by the existing system update page.
mod cache;
pub(super) mod github;
mod install;
#[cfg(feature = "legacy-postgres")]
mod install_receipt;
mod package;
mod restart;
mod switch;
use crate::{Store, auth::scoped::AdminReader};
use axum::{
    Extension, Json, Router,
    extract::{RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use github::{Release, ReleaseInfo};
use serde::Serialize;
use serde_json::{Value, json};
use std::{cmp::Reverse, collections::HashSet, sync::Arc};
use tokio::sync::Mutex;

pub(crate) const VERSION: &str = "/api/v1/admin/system/version";
pub(crate) const CHECK: &str = "/api/v1/admin/system/check-updates";
pub(crate) const ROLLBACK_OPTIONS: &str = "/api/v1/admin/system/rollback-versions";
pub(crate) const RESTART: &str = "/api/v1/admin/system/restart";
pub(crate) const UPDATE: &str = "/api/v1/admin/system/update";
pub(crate) const ROLLBACK: &str = "/api/v1/admin/system/rollback";

enum Action {
    Restart,
    Update,
    Rollback(String),
}
impl Action {
    fn route(&self) -> &'static str {
        match self {
            Self::Restart => RESTART,
            Self::Update => UPDATE,
            Self::Rollback(_) => ROLLBACK,
        }
    }
    fn scope(&self) -> &'static str {
        match self {
            Self::Restart => "admin.system.restart",
            Self::Update => "admin.system.update",
            Self::Rollback(_) => "admin.system.rollback",
        }
    }
    fn operation(&self) -> String {
        match self {
            Self::Rollback(s) if !s.is_empty() => format!("rollback:{s}"),
            _ => self.scope().trim_start_matches("admin.system.").to_owned(),
        }
    }
}
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Serialize)]
struct Update {
    current_version: &'static str,
    latest_version: String,
    has_update: bool,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "github::public_info"
    )]
    release_info: Option<ReleaseInfo>,
    cached: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
    build_type: &'static str,
}

type RefreshLock = Arc<Mutex<()>>;

pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route(VERSION, get(version))
        .route(RESTART, post(restart::handle))
        .route(UPDATE, post(install::update))
        .route(ROLLBACK, post(install::rollback))
        .route(CHECK, get(check))
        .route(ROLLBACK_OPTIONS, get(rollback_options))
        .layer(Extension(RefreshLock::default()))
}

fn version_parts(tag: &str) -> [i64; 3] {
    let mut parts = [0; 3];
    for (part, text) in parts
        .iter_mut()
        .zip(tag.strip_prefix('v').unwrap_or(tag).split('.'))
    {
        *part = text.parse().unwrap_or(0);
    }
    parts
}

impl Update {
    fn new(release: Option<Release>) -> Self {
        let (latest, info) = match release {
            Some(r) => (
                r.tag_name
                    .strip_prefix('v')
                    .unwrap_or(&r.tag_name)
                    .to_owned(),
                Some(r.info),
            ),
            None => (CURRENT.to_owned(), None),
        };
        Self {
            current_version: CURRENT,
            has_update: version_parts(&latest) > version_parts(CURRENT),
            latest_version: latest,
            release_info: info,
            cached: false,
            warning: None,
            build_type: if option_env!("EASYAPI_BUILD_TYPE") == Some("release") {
                "release"
            } else {
                "source"
            },
        }
    }
}

async fn lookup(store: &Store, lock: &RefreshLock, force: bool) -> Update {
    let _refresh = lock.lock().await;
    if !force && let Some(release) = cache::read(&store.0).await {
        let mut info = Update::new(Some(release));
        info.cached = true;
        return info;
    }
    let start = cache::now_us();
    match github::latest(store).await {
        Ok(release) => {
            // A cache write failure must not discard fresh release metadata.
            let _ = cache::save(&store.0, start, &release).await;
            Update::new(Some(release))
        }
        Err(reason) => {
            let release = cache::read(&store.0).await;
            let from_cache = release.is_some();
            let mut info = Update::new(release);
            info.cached = from_cache;
            info.warning = Some(if from_cache {
                format!("Using cached data: {reason}")
            } else {
                reason
            });
            info
        }
    }
}

async fn version(
    State(store): State<Store>,
    _: AdminReader,
    Extension(lock): Extension<RefreshLock>,
) -> Json<Value> {
    let info = lookup(&store, &lock, false).await;
    super::ok(json!({"version":info.current_version}))
}

async fn check(
    State(store): State<Store>,
    _: AdminReader,
    Extension(lock): Extension<RefreshLock>,
    RawQuery(raw): RawQuery,
) -> Json<Value> {
    let force = form_urlencoded::parse(raw.as_deref().unwrap_or_default().as_bytes())
        .find(|(key, _)| key == "force")
        .is_some_and(|(_, value)| value == "true");
    super::ok(lookup(&store, &lock, force).await)
}

#[derive(Serialize)]
struct Candidate {
    version: String,
    published_at: String,
    html_url: String,
}

fn candidates(rows: Vec<Option<Release>>, current: &str) -> Vec<Candidate> {
    eligible(rows, current)
        .into_iter()
        .map(|release| Candidate {
            version: release
                .tag_name
                .strip_prefix('v')
                .unwrap_or(&release.tag_name)
                .to_owned(),
            published_at: release.info.published_at,
            html_url: release.info.html_url,
        })
        .collect()
}

fn eligible(rows: Vec<Option<Release>>, current: &str) -> Vec<Release> {
    let current = version_parts(current);
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for release in rows
        .into_iter()
        .flatten()
        .filter(|r| !r.draft && !r.prerelease)
    {
        let version = release
            .tag_name
            .strip_prefix('v')
            .unwrap_or(&release.tag_name);
        if !version.is_empty()
            && version_parts(version) < current
            && seen.insert(version.to_owned())
        {
            candidates.push(release);
        }
    }
    candidates.sort_by_key(|r| Reverse(version_parts(&r.tag_name)));
    candidates.truncate(3);
    candidates
}

async fn rollback_options(State(store): State<Store>, _: AdminReader) -> Response {
    match github::recent(&store).await {
        Ok(rows) => super::ok(json!({"versions": candidates(rows, CURRENT)})).into_response(),
        Err(message) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"code":500,"message":message})),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_candidates_exclude_preview_duplicate_and_current_versions_before_capping() {
        let rows = serde_json::from_value(json!([
            null, {"tag_name":"v0.1.7"}, {"tag_name":"v0.1.12"}, {"tag_name":"v0.1.8","draft":true,"published_at":null},
            {"tag_name":"v0.1.15","prerelease":true}, {"tag_name":"v0.1.9"}, {"tag_name":"0.1.9"},
            {"tag_name":"v0.1.10","name":null,"body":null}, {"tag_name":"v0.1.6"}
        ])).unwrap();
        let selected = candidates(rows, "0.1.12");
        assert_eq!(
            selected
                .iter()
                .map(|item| &*item.version)
                .collect::<Vec<_>>(),
            ["0.1.10", "0.1.9", "0.1.7"]
        );
    }
}
