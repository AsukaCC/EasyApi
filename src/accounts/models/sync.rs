use super::{ModelAccount, cache, crypto, discovery, preview};
use crate::{
    Store,
    accounts::{
        Result, account_id, codex_catalog, connection_test::ProbeActor, dto::PrivateFields,
    },
    auth::scoped::AdminCredential,
    proxies,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Response,
};
use serde_json::json;
use std::time::{Duration, SystemTime};

pub(in crate::accounts) async fn sync(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response> {
    let who = ProbeActor::ModelSync(actor);
    let id = account_id(&raw)?;
    let mut tx = store.0.begin().await?;
    who.authorize(&mut tx, &id).await?;
    let mut row = ModelAccount::load(&mut tx, &id).await?;
    if row.platform == "openai" && row.kind == "oauth" {
        let manifest = codex_catalog::manifest_request(&mut tx, &store, &id, "").await?;
        tx.commit().await?;
        let Ok(request) = manifest else {
            return Ok(preview::failure(
                StatusCode::BAD_GATEWAY,
                CODEX_REQUEST_FAILED,
            ));
        };
        return sync_codex(&store, &who, &id, &row, request).await;
    }
    tx.commit().await?;
    if row.platform == "grok" {
        return super::grok::sync(&store, &who, &id).await;
    }
    let Some(provider) = discovery::Provider::for_sync(&row.platform, &row.kind) else {
        return Ok(preview::unsupported(&row.platform, &row.kind));
    };
    let mut private = crypto::open(&store.1, &id, &row.envelope)?;
    if provider == discovery::Provider::Gemini && row.kind == "oauth" {
        if let Err(message) =
            provider.endpoint(&store.8.url_allowlist, &private.credentials, &row.kind)
        {
            return Ok(preview::failure(StatusCode::BAD_REQUEST, message));
        }
        if discovery::gemini_code_assist(&private.credentials) {
            return Ok(preview::failure(
                StatusCode::BAD_REQUEST,
                discovery::CODE_ASSIST_UNSUPPORTED,
            ));
        }
        match super::super::connection_test::prepare_gemini_catalog(
            &store,
            &who,
            &id,
            &row.envelope,
            row.proxy_id.as_deref(),
            &mut private,
        )
        .await
        {
            Ok(Some(envelope)) => row.envelope = envelope,
            Ok(None) => {}
            Err(_) => {
                who.authorize(&mut *store.0.acquire().await?, &id).await?;
                return Ok(preview::failure(
                    StatusCode::BAD_GATEWAY,
                    "Failed to get Gemini access token",
                ));
            }
        }
    }
    let found = match tokio::time::timeout(
        Duration::from_secs(20),
        discovery::fetch(
            &store,
            provider,
            &row.kind,
            row.proxy_id.as_deref(),
            &private,
            false,
        ),
    )
    .await
    {
        Ok(Ok(found)) => found,
        Ok(Err((status, message))) => return Ok(preview::failure(status, &message)),
        Err(_) => {
            return Ok(preview::failure(
                StatusCode::BAD_GATEWAY,
                "Failed to request upstream model list",
            ));
        }
    };
    save(&store, &who, &id, &row, private, found, None).await
}

fn changed() -> Response {
    preview::failure(
        StatusCode::BAD_REQUEST,
        "Model catalog changed during sync; reload the model list",
    )
}

pub(super) const CODEX_REQUEST_FAILED: &str = "Failed to request OpenAI Codex model list";

async fn sync_codex(
    store: &Store,
    who: &ProbeActor,
    id: &str,
    row: &ModelAccount,
    request: codex_catalog::ManifestRequest,
) -> Result<Response> {
    let fetched = request.fetch(store, None).await;
    let body = match fetched {
        Ok(Some((body, _))) if !body.is_empty() => body,
        Ok(_) => {
            return Ok(preview::failure(
                StatusCode::BAD_GATEWAY,
                "OpenAI Codex returned no model list",
            ));
        }
        Err(error) => {
            if matches!(error, codex_catalog::ManifestError::Unauthorized(_)) {
                let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
                who.authorize(&mut tx, id).await?;
                if !current(&mut tx, store, id, row, Some(&request)).await? {
                    return Ok(changed());
                }
                request.record_rejection_on(&mut tx, store, &error).await?;
                tx.commit().await?;
            }
            return Ok(preview::failure(
                StatusCode::BAD_GATEWAY,
                CODEX_REQUEST_FAILED,
            ));
        }
    };
    let Some(models) = discovery::parse(&body) else {
        return Ok(preview::failure(
            StatusCode::BAD_GATEWAY,
            "OpenAI Codex model list response was not valid JSON",
        ));
    };
    if models.is_empty() {
        return Ok(preview::failure(
            StatusCode::BAD_GATEWAY,
            "OpenAI Codex returned no supported models",
        ));
    }
    let private = crypto::open(&store.1, id, &row.envelope)?;
    let found = discovery::Fetched {
        body,
        models,
        configured: false,
    };
    save(store, who, id, row, private, found, Some(&request)).await
}

async fn current(
    db: &mut sqlx::SqliteConnection,
    store: &Store,
    id: &str,
    row: &ModelAccount,
    manifest: Option<&codex_catalog::ManifestRequest>,
) -> Result<bool> {
    if ModelAccount::load(db, id).await? != *row {
        return Ok(false);
    }
    if let Some(request) = manifest {
        return Ok(codex_catalog::manifest_request(db, store, id, "")
            .await?
            .is_ok_and(|fresh| request.same_source(&fresh)));
    }
    Ok(true)
}

async fn save(
    store: &Store,
    who: &ProbeActor,
    id: &str,
    row: &ModelAccount,
    mut private: PrivateFields,
    found: discovery::Fetched,
    manifest: Option<&codex_catalog::ManifestRequest>,
) -> Result<Response> {
    let (catalog, capabilities, source) = preview::catalog(
        store,
        &row.platform,
        &row.kind,
        row.proxy_id.as_deref(),
        &found,
        &private,
        true,
    )
    .await;
    let hash = cache::config_hash(&row.platform, &row.kind, &private.credentials)
        .ok_or(proxies::Error::Storage)?;
    let now = chrono::DateTime::<chrono::Utc>::from(SystemTime::now());
    let mut snapshot = json!({"config_hash":hash,"synced_at":now,"catalog":catalog});
    if found.configured {
        snapshot["configured"] = true.into();
        snapshot["mapping"] = json!(found.models);
    }
    let extra = private.extra.get_or_insert_with(Default::default);
    extra.insert("upstream_model_catalog".into(), snapshot);
    if !capabilities.is_empty() {
        extra.insert("upstream_model_metadata".into(),json!({"source":source,"synced_at":now.to_rfc3339_opts(chrono::SecondsFormat::Secs,true),"models":capabilities}));
    }
    let sealed = crypto::seal(&store.1, id, &private)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    who.authorize(&mut tx, id).await?;
    if !current(&mut tx, store, id, row, manifest).await? {
        return Ok(changed());
    }
    sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
        .bind(sealed)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(proxies::success(catalog))
}
