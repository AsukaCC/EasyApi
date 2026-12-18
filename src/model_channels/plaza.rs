use super::{Error, Result, success, supported::Channel};
use crate::{Store, auth, groups, settings::model_plaza};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

pub(super) async fn get(
    State(store): State<Store>,
    headers: HeaderMap,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    if let Ok(raw) = Store::bearer(&headers) {
        store.check_panel_session(raw, true).await?;
    }
    let data = load(&store, &headers, zone).await?;
    Ok((
        [
            (header::VARY, "Accept-Language"),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        success(data),
    )
        .into_response())
}

async fn load(store: &Store, headers: &HeaderMap, zone: chrono_tz::Tz) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    let who = if headers
        .get(header::AUTHORIZATION)
        .is_some_and(|h| !h.as_bytes().trim_ascii().is_empty())
    {
        Some(store.panel_owner_role_on(&mut tx, headers).await?)
    } else {
        if auth::backend_restricts(&mut tx, "").await? {
            return Err(auth::Error::BackendSelfService.into());
        }
        None
    };
    let cfg = model_plaza::read(&mut tx)
        .await
        .map_err(|_| Error::Page(StatusCode::NOT_FOUND, "Model plaza is not enabled"))?;
    let is_admin = who.as_ref().is_some_and(|(_, role)| role == "admin");
    if !cfg.model_plaza_enabled || (!is_admin && !cfg.model_plaza_user_visible) {
        return Err(Error::Page(
            StatusCode::NOT_FOUND,
            "Model plaza is not enabled",
        ));
    }
    if cfg.model_plaza_require_auth && who.is_none() {
        return Err(Error::Page(
            StatusCode::UNAUTHORIZED,
            "Authentication required",
        ));
    }
    let lang = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let groups = groups::plaza_groups(
        &mut tx,
        who.as_ref().map(|(id, _)| id.as_str()),
        lang,
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).with_timezone(&zone),
    )
    .await
    .map_err(Error::Pricing)?;
    let ids: BTreeSet<_> = groups.iter().map(|g| &g.channel).collect();
    let channel_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT id,config FROM model_channels WHERE id IN (SELECT value FROM json_each(?))",
    )
    .bind(json!(ids).to_string())
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let catalog = store.8.price_catalog.snapshot();
    let mut channels = HashMap::new();
    for (id, raw) in channel_rows {
        let ch: Channel = serde_json::from_str(&raw).map_err(|_| auth::Error::Unavailable)?;
        channels.insert(id, ch.supported(&catalog));
    }
    let mut out = Vec::new();
    for group in groups {
        let channel = channels
            .get(&group.channel)
            .ok_or(auth::Error::Unavailable)?;
        let mut models = Vec::new();
        for m in channel.iter().filter(|m| m.platform == group.platform) {
            let price = if let Some(rule) = groups::matched_price(&group.prices, &m.name) {
                Some(rule.display_price())
            } else {
                m.pricing.clone().map(|mut p| {
                    p.apply_image_prices(&group.image_tiers);
                    p
                })
            };
            models.push(json!({"name":m.name,"platform":m.platform,"pricing":price,"official_pricing":m.official}));
        }
        if !models.is_empty() {
            let mut data = group.data;
            data["models"] = Value::Array(models);
            out.push(data);
        }
    }
    Ok(json!({"description":cfg.model_plaza_description,"groups":out}))
}
