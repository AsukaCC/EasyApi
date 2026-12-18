use super::{
    Error, Result,
    supported::{Channel, Model},
};
use crate::{Store, auth, groups, settings::available_channels};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::Response,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn sections(groups: &[Value], models: &[Model]) -> Vec<Value> {
    let mut platforms = BTreeMap::<&str, Vec<&Value>>::new();
    for group in groups.iter().filter(|group| group["platform"] == "openai") {
        platforms.entry("openai").or_default().push(group);
    }
    platforms
        .into_iter()
        .map(|(platform, groups)| {
            let supported: Vec<_> = models
                .iter()
                .filter(|m| m.platform == platform)
                .map(|m| json!({"platform":m.platform,"name":m.name,"pricing":m.pricing}))
                .collect();
            json!({"platform":platform,"groups":groups,"supported_models":supported})
        })
        .collect()
}

pub(super) async fn get(State(store): State<Store>, headers: HeaderMap) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let (user, role) = store.panel_owner_role_on(&mut tx, &headers).await?;
    let settings = available_channels::read(&mut tx).await?;
    if role != "admin" && !settings.available_channels_user_visible {
        return Err(Error::Page(StatusCode::NOT_FOUND, "Feature is disabled"));
    }
    if !settings.available_channels_enabled {
        return Ok(groups::success(json!([])));
    }
    let lang = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let mut visible = groups::available_channel_groups(&mut tx, &user, lang)
        .await
        .map_err(Error::Pricing)?;
    let mut rows:Vec<(String,String,String,String)>=sqlx::query_as("SELECT id,name,description,config FROM model_channels WHERE id IN (SELECT value FROM json_each(?)) ORDER BY id")
        .bind(json!(visible.keys().collect::<Vec<_>>()).to_string()).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    rows.sort_by_cached_key(|(_, name, _, _)| name.to_lowercase());
    let catalog = store.8.price_catalog.snapshot();
    let mut channels = Vec::new();
    for (id, name, description, raw) in rows {
        let group_list = visible.remove(&id).ok_or(auth::Error::Unavailable)?;
        let channel: Channel = serde_json::from_str(&raw).map_err(|_| auth::Error::Unavailable)?;
        let platforms = sections(&group_list, &channel.supported(&catalog));
        if !platforms.is_empty() {
            channels.push(json!({"name":name,"description":description,"platforms":platforms}));
        }
    }
    Ok(groups::success(Value::Array(channels)))
}
