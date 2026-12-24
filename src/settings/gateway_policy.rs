//! Control plane for the single-process OpenAI scheduler.
use crate::{
    Store,
    auth::{Admin, Error},
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use gateway_core::policy::Policy;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, RwLock},
    time::Duration,
};

mod repo;

#[derive(Default, Clone)]
struct Version {
    revision: i64,
    policy: Option<Arc<Policy>>,
}

// Cloning Store shares committed versions. Pinning affects only that request's
// clone, including its account reselections, retries and detached stream tasks.
#[derive(Default, Clone)]
pub(crate) struct Runtime {
    current: Arc<RwLock<Version>>,
    pinned: Option<Arc<Policy>>,
}

impl Runtime {
    fn current(&self) -> Version {
        self.current
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn publish(&self, next: Version) {
        let mut current = self.current.write().unwrap_or_else(|e| e.into_inner());
        if next.revision > current.revision {
            *current = next;
        }
    }
}

impl Store {
    pub(crate) fn gateway_policy(&self) -> Arc<Policy> {
        self.19
            .pinned
            .clone()
            .or_else(|| self.19.current().policy)
            .unwrap_or_else(|| self.8.openai_gateway.clone())
    }

    pub(crate) fn pin_gateway_policy(&mut self) {
        self.19.pinned = Some(
            self.19
                .current()
                .policy
                .unwrap_or_else(|| self.8.openai_gateway.clone()),
        );
    }

    pub(crate) fn gateway_session_ttl(&self) -> Duration {
        self.8.session_ttl(&self.gateway_policy())
    }
}

fn document(store: &Store, version: &Version) -> Json<Value> {
    let policy = version.policy.as_deref().unwrap_or(&store.8.openai_gateway);
    super::ok(json!({
        "revision":version.revision,
        "source": if version.policy.is_some() { "admin" } else { "deployment" },
        "policy":policy,
        "fixed_session_seconds":store.8.fixed_session_seconds(),
        "response_seconds":store.8.response_id_ttl().as_secs(),
    }))
}

pub(super) async fn targets(State(store): State<Store>, _: Admin) -> Result<Json<Value>, Error> {
    Ok(super::ok(
        repo::choices(&store.0, store.8.simple_mode).await?,
    ))
}

pub(super) async fn read(State(store): State<Store>, _: Admin) -> Json<Value> {
    document(&store, &store.19.current())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    revision: i64,
    // Explicit null returns to deployment policy. Missing is always invalid.
    policy: Value,
}

fn parse(raw: Value) -> Result<Option<Arc<Policy>>, &'static str> {
    if raw.is_null() {
        return Ok(None);
    }
    // YAML allows omitted defaults. The editor replaces a complete document
    // and must not silently reset omitted limits or shifts to defaults.
    let defaults = json!(Policy::default());
    if !defaults
        .as_object()
        .unwrap()
        .keys()
        .all(|k| raw.get(k).is_some())
    {
        return Err("Incomplete gateway policy");
    }
    let p: Policy = serde_json::from_value(raw).map_err(|_| "Invalid gateway policy")?;
    p.validate()
        .map_err(|_| "Invalid gateway limits, weights or schedule")?;
    if p.shifts.len() > 512
        || p.shifts.iter().any(|s| {
            s.accounts.len() + s.groups.len() > 2048
                || s.accounts
                    .iter()
                    .chain(&s.groups)
                    .any(|id| id.len() > 128 || id.trim() != id)
        })
    {
        return Err("Invalid shift targets");
    }
    Ok(Some(Arc::new(p)))
}

pub(super) async fn update(
    State(store): State<Store>,
    headers: HeaderMap,
    body: Result<Json<Change>, JsonRejection>,
) -> Result<Response, Error> {
    let claims = store.admin_claims(&headers)?;
    let Ok(Json(change)) = body else {
        return Ok(super::cooldown::bad("Invalid gateway policy document"));
    };
    let policy = match parse(change.policy) {
        Ok(p) => p,
        Err(message) => return Ok(super::cooldown::bad(message)),
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &claims).await?;
    let previous = store.19.current();
    if change.revision != previous.revision {
        return Ok(conflict());
    }
    if !repo::valid_targets(
        &mut tx,
        policy.as_deref(),
        previous
            .policy
            .as_deref()
            .unwrap_or(&store.8.openai_gateway),
        store.8.simple_mode,
    )
    .await?
    {
        return Ok((StatusCode::BAD_REQUEST, Json(json!({"code":400,"reason":"INVALID_SHIFT_TARGET","message":"Select existing OpenAI accounts or groups"}))).into_response());
    }
    let Some(version) = repo::replace(&mut tx, previous.revision, policy).await? else {
        return Ok(conflict());
    };
    let response = document(&store, &version);
    // Once COMMIT starts, even a disconnected editor must not leave the
    // running engine on an older revision. No database lock spans a request.
    tokio::spawn(async move {
        tx.commit().await?;
        store.19.publish(version);
        Ok::<_, sqlx::Error>(())
    })
    .await
    .map_err(|_| sqlx::Error::Protocol("gateway policy writer stopped".into()))??;
    Ok(response.into_response())
}

fn conflict() -> Response {
    (StatusCode::CONFLICT, Json(json!({"code":409,"reason":"GATEWAY_POLICY_CHANGED","message":"Reload before saving this gateway policy"}))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn saved_policy_survives_reopen() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("persist.db");
        let store = Store::open(&path).await.unwrap();
        let mut tx = store.0.begin().await.unwrap();
        let p = Policy {
            key_rpm: 16,
            ..Default::default()
        };
        repo::replace(&mut tx, 0, Some(Arc::new(p)))
            .await
            .unwrap()
            .unwrap();
        tx.commit().await.unwrap();
        store.0.close().await;
        let reopened = Store::open(&path).await.unwrap();
        assert_eq!(reopened.gateway_policy().key_rpm, 16);
        assert_eq!(reopened.19.current().revision, 1);
    }

    #[test]
    fn replacements_require_the_full_valid_document() {
        let mut v = json!(Policy::default());
        assert!(parse(v.clone()).unwrap().is_some());
        assert!(parse(Value::Null).unwrap().is_none());
        assert!(parse(json!({"strategy":"smart"})).is_err());
        assert!(serde_json::from_value::<Change>(json!({"revision":0})).is_err());
        for (key, bad) in [
            ("weights", json!([0, 0, 0, 0, 0, 0])),
            ("reset_windows", json!([0.11, 1, 1])),
            ("max_rotations", json!(32)),
            ("timezone", json!("Nowhere/Broken")),
            (
                "shifts",
                json!([{"groups":["a"],"days":[1],"start_minute":0,"end_minute":0}]),
            ),
            ("unknown", json!(true)),
        ] {
            let mut test = v.clone();
            test[key] = bad;
            assert!(parse(test).is_err(), "{key}");
        }
        v["shifts"] = json!([{"groups":["a"],"days":[1],"start_minute":1320,"end_minute":60}]);
        assert!(parse(v).is_ok());
    }

    #[tokio::test]
    async fn a_retry_keeps_its_snapshot_and_old_commits_cannot_replace_newer_ones() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(&d.path().join("policy.db")).await.unwrap();
        let mut attempt = store.clone();
        attempt.pin_gateway_policy();
        let policy = Policy {
            key_rpm: 8,
            session_hours: 7,
            ..Default::default()
        };
        store.19.publish(Version {
            revision: 2,
            policy: Some(Arc::new(policy)),
        });
        store.19.publish(Version {
            revision: 1,
            policy: None,
        });
        assert_eq!(store.gateway_policy().key_rpm, 8);
        assert_eq!(attempt.gateway_policy().key_rpm, 0);
        assert_eq!(attempt.gateway_session_ttl().as_secs(), 86400);
        attempt.pin_gateway_policy();
        assert_eq!(attempt.gateway_session_ttl().as_secs(), 7 * 3600);
        store.19.publish(Version {
            revision: 3,
            policy: None,
        });
        assert_eq!(store.gateway_policy().key_rpm, 0);
        assert_eq!(attempt.gateway_policy().key_rpm, 8);
    }
}
