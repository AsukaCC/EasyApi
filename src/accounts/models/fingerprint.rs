//! Catalog used by the original admin fingerprint model selector.
mod options;
use super::{ModelAccount, PrivateFields, cache, crypto, discovery, preview};
use crate::{
    Store,
    accounts::fingerprint::Actor,
    accounts::{Error, account_id, codex_catalog},
    auth::scoped::AdminCredential,
    personal_keys::fingerprint::selected,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response, Result},
};
use chrono::{DateTime, Utc};
pub(in crate::accounts) use options::text_model;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, SystemTime},
};

#[derive(Deserialize)]
pub(in crate::accounts) struct Selection {
    #[serde(default)]
    api_key_id: String,
}

fn unavailable(message: impl AsRef<str>) -> axum::response::ErrorResponse {
    let body = json!({
        "code":502,
        "reason":"FINGERPRINT_MODELS_UNAVAILABLE",
        "message":message.as_ref()
    });
    (StatusCode::BAD_GATEWAY, Json(body)).into_response().into()
}
fn mapped(private: &PrivateFields) -> BTreeSet<String> {
    cache::model_map(private.credentials.get("model_mapping"))
        .into_values()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && !s.contains('*') && !super::retired(s))
        .collect()
}

fn cached(private: &PrivateFields, hash: &str) -> Option<Value> {
    let snapshot = private.extra.as_ref()?.get("upstream_model_catalog")?;
    if snapshot["config_hash"].as_str()? != hash {
        return None;
    }
    let time = DateTime::parse_from_rfc3339(snapshot["synced_at"].as_str()?).ok()?;
    if time.timestamp_micros() == -62135596800000000 {
        return None;
    }
    if snapshot["configured"] == true {
        let saved: Vec<String> = serde_json::from_value(snapshot["mapping"].clone()).ok()?;
        if !mapped(private).iter().eq(saved.iter()) {
            return None;
        }
    }
    let catalog = &snapshot["catalog"];
    serde_json::from_value::<Vec<String>>(catalog["models"].clone()).ok()?;
    Some(catalog.clone())
}

async fn authorize(db: &mut SqliteConnection, actor: Actor<'_>, id: &str, key: &str) -> Result<()> {
    let owner = actor.owner(db, id, SystemTime::now().into(), false).await?;
    selected(db, &owner, id, key, SystemTime::now().into()).await?;
    Ok(())
}

pub(in crate::accounts) async fn list(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    Query(query): Query<Selection>,
) -> Result<Response> {
    let id = account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    let catalog = catalog(
        &store,
        Actor::ScheduleEditor(&actor),
        &id,
        &query.api_key_id,
        None,
    )
    .await?;
    Ok(crate::accounts::fingerprint::private(catalog.models))
}

pub(in crate::accounts) struct Catalog {
    pub(in crate::accounts) models: Value,
    row: ModelAccount,
}
impl Catalog {
    pub(in crate::accounts) fn native(&self) -> bool {
        !matches!(self.row.kind.as_str(), "apikey" | "upstream")
    }
    pub(in crate::accounts) async fn recheck(
        &self,
        db: &mut SqliteConnection,
        id: &str,
    ) -> Result<()> {
        if ModelAccount::load(db, id).await? != self.row {
            return Err(unavailable(
                "Account configuration changed; reload the model list",
            ));
        }
        Ok(())
    }
}

pub(in crate::accounts) async fn catalog(
    store: &Store,
    actor: Actor<'_>,
    id: &str,
    key: &str,
    selection: Option<(&str, &str)>,
) -> Result<Catalog> {
    tokio::time::timeout(
        Duration::from_secs(20),
        load(store, actor, id, key, selection),
    )
    .await
    .map_err(|_| unavailable("Could not fetch the upstream model list"))?
}
async fn load(
    store: &Store,
    actor: Actor<'_>,
    id: &str,
    key: &str,
    selection: Option<(&str, &str)>,
) -> Result<Catalog> {
    // Serialize cache fills for this account. Each waiter still authorizes its own key.
    let lock = {
        let mut locks = store
            .4
            .fingerprint_locks
            .lock()
            .map_err(|_| Error::Storage)?;
        locks.retain(|_, v| v.strong_count() > 0);
        let slot = locks.entry(id.to_owned()).or_default();
        slot.upgrade().unwrap_or_else(|| {
            let lock = Arc::new(tokio::sync::Mutex::new(()));
            *slot = Arc::downgrade(&lock);
            lock
        })
    };
    let _guard = lock.lock().await;
    let mut refreshed = false;
    let (mut row, private, hash, manifest) = loop {
        let mut tx = store.0.begin().await.map_err(Error::from)?;
        authorize(&mut tx, actor, id, key).await?;
        let row = ModelAccount::load(&mut tx, id).await?;
        let private = crypto::open(&store.1, id, &row.envelope)?;
        if selection.is_some() {
            super::super::protection::validate_integrity(private.extra.as_ref())
                .map_err(super::super::protection::invalid_integrity)?;
        }
        if selection.is_some()
            && private.extra.as_ref().is_some_and(|extra| {
                super::super::connection_test::requires_protection(&row.platform, &row.kind, extra)
            })
        {
            return Err(Error::ProxyFailure(
                StatusCode::NOT_IMPLEMENTED,
                "",
                "This account protection mode is not yet supported for model fingerprinting",
            )
            .into());
        }
        let api = matches!(row.kind.as_str(), "apikey" | "upstream");
        if !matches!(row.platform.as_str(), "openai" | "anthropic")
            || private
                .extra
                .as_ref()
                .and_then(|e| e.get("synthetic_ui_test"))
                .and_then(Value::as_bool)
                == Some(true)
            || api
                && private
                    .credentials
                    .get("api_key")
                    .and_then(Value::as_str)
                    .is_none_or(|s| s.trim().is_empty())
        {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "UNSUPPORTED_FINGERPRINT_ACCOUNT",
                "Model fingerprinting supports OpenAI and Anthropic accounts; API key and upstream accounts also need an API key",
            ).into());
        }
        if let Some((model, protocol)) = selection {
            options::validate_request(model, protocol, !api)?;
        }
        let hash = cache::config_hash(&row.platform, &row.kind, &private.credentials)
            .ok_or(Error::Storage)?;
        if let Some(catalog) = cached(&private, &hash) {
            return Ok(Catalog {
                row,
                models: options::models(&catalog, &private),
            });
        }
        if row.platform == "anthropic"
            && row.kind == "oauth"
            && private
                .credentials
                .get("access_token")
                .and_then(Value::as_str)
                .is_none_or(|s| s.trim().is_empty())
        {
            if refreshed {
                return Err(unavailable("Failed to get Anthropic access token"));
            }
            tx.commit().await.map_err(Error::from)?;
            let mut tx = store
                .0
                .begin_with("BEGIN IMMEDIATE")
                .await
                .map_err(Error::from)?;
            authorize(&mut tx, actor, id, key).await?;
            if ModelAccount::load(&mut tx, id).await? != row {
                refreshed = true;
                continue;
            }
            crate::accounts::refresh::rotate_due_token(store, tx, id, &row.envelope, true)
                .await
                .map_err(|_| unavailable("Failed to get Anthropic access token"))?;
            refreshed = true;
            continue;
        }
        let manifest = if row.platform == "openai" && row.kind == "oauth" {
            Some(
                codex_catalog::manifest_request(&mut tx, store, id, "")
                    .await?
                    .map_err(|_| unavailable("Failed to request OpenAI Codex model list"))?,
            )
        } else {
            None
        };
        tx.commit().await.map_err(Error::from)?;

        break (row, private, hash, manifest);
    };

    let fetched = if let Some(request) = manifest {
        let body = request
            .oauth_body(store)
            .await
            .map_err(|_| unavailable("Failed to request OpenAI Codex model list"))?;
        let models = discovery::parse(&body)
            .ok_or_else(|| unavailable("OpenAI Codex model list response was not valid JSON"))?;
        if models.is_empty() {
            return Err(unavailable("OpenAI Codex returned no supported models"));
        }
        discovery::Fetched {
            models,
            body,
            configured: false,
        }
    } else if let Some(provider) = discovery::Provider::for_sync(&row.platform, &row.kind) {
        discovery::fetch(
            store,
            provider,
            &row.kind,
            row.proxy_id.as_deref(),
            &private,
            false,
        )
        .await
        .map_err(|(_, msg)| unavailable(msg))?
    } else {
        let models = mapped(&private);
        if models.is_empty() {
            return Err(unavailable(format!(
                "Unsupported {} account type for upstream model sync: {}",
                if row.platform == "openai" {
                    "OpenAI"
                } else {
                    "Anthropic"
                },
                row.kind
            )));
        }
        // Native transports without a list endpoint expose current mappings directly.
        return Ok(Catalog {
            row,
            models: options::models(&json!({"models":models}), &private),
        });
    };
    let catalog =
        json!({"models":fetched.models,"metadata":preview::metadata(&fetched.body,false)});
    let options = options::models(&catalog, &private);
    let mut snapshot = json!({"config_hash":hash,"synced_at":DateTime::<Utc>::from(SystemTime::now()),"catalog":catalog});
    if fetched.configured {
        snapshot["configured"] = true.into();
        snapshot["mapping"] = json!(fetched.models);
    }
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    authorize(&mut tx, actor, id, key).await?;
    let current = ModelAccount::load(&mut tx, id).await?;
    if current != row {
        return Err(unavailable(
            "Account configuration changed; reload the model list",
        ));
    }
    let mut envelope: Value = crypto::open_json(&store.1, id, &row.envelope)?;
    let extra = envelope
        .as_object_mut()
        .ok_or(Error::Storage)?
        .entry("extra")
        .or_insert(Value::Null);
    if extra.is_null() {
        *extra = json!({});
    }
    extra
        .as_object_mut()
        .ok_or(Error::Storage)?
        .insert("upstream_model_catalog".into(), snapshot);
    let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&envelope).map_err(|_| Error::Storage)?);
    row.envelope = crypto::seal_bytes(&store.1, id, &bytes)?;
    sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
        .bind(&row.envelope)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(Error::from)?;
    tx.commit().await.map_err(Error::from)?;
    Ok(Catalog {
        row,
        models: options,
    })
}
