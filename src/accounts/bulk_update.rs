use super::{
    Error, Result, bulk_rate::Rate, list::Filters, notify_bulk_change,
    scheduling_fields::SchedulingFields,
};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
    settings::ScopedKeyPolicy,
};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::{Value, json, value::RawValue};
use std::collections::BTreeSet;

#[derive(Default)]
struct Request {
    group_ids: Option<Vec<Option<String>>>,
    account_ids: Option<Vec<Option<String>>>,
    filters: Option<Filters>,
    rate: Option<Rate>,
    settings: SchedulingFields,
    metadata: super::bulk_metadata::Metadata,
    openai: super::bulk_openai::Changes,
    credentials: super::bulk_credentials::Changes,
}

struct Fields;

impl<'de> Visitor<'de> for Fields {
    type Value = Vec<(String, &'de RawValue)>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<Self::Value, M::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = map.next_entry()? {
            entries.push(entry);
        }
        Ok(entries)
    }
}

fn fields(input: &RawValue) -> Result<Vec<(String, &RawValue)>> {
    serde_json::Deserializer::from_str(input.get())
        .deserialize_map(Fields)
        .map_err(|_| Error::Bad("Invalid request"))
}

fn decode(bytes: &[u8]) -> Result<Request> {
    let invalid = || Error::Bad("Invalid request");
    let input = <&RawValue>::deserialize(&mut serde_json::Deserializer::from_slice(bytes))
        .map_err(|_| invalid())?;
    let mut decoded = Request::default();
    if input.get() == "null" {
        return Ok(decoded);
    }
    let mut filter_values = None;
    for (key, raw) in fields(input)? {
        let value = raw.get();
        match key.to_ascii_lowercase().as_str() {
            "account_ids" => {
                decoded.account_ids = serde_json::from_str(value).map_err(|_| invalid())?;
            }
            "group_ids" => {
                decoded.group_ids = serde_json::from_str(value).map_err(|_| invalid())?
            }
            "rate_multiplier" => decoded.rate = Rate::decode(value)?,
            "schedulable" => {
                decoded.settings.schedulable = serde_json::from_str(value).map_err(|_| invalid())?
            }
            "concurrency" => {
                decoded.settings.concurrency = serde_json::from_str(value).map_err(|_| invalid())?
            }
            "priority" => {
                decoded.settings.priority = serde_json::from_str(value).map_err(|_| invalid())?
            }
            "load_factor" => {
                decoded.settings.load_factor = serde_json::from_str(value).map_err(|_| invalid())?
            }
            "status" if value != "null" => {
                let status: String = serde_json::from_str(value).map_err(|_| invalid())?;
                decoded.settings.status = (!status.is_empty()).then_some(status);
            }
            "filters" if value == "null" => filter_values = None,
            "filters" => {
                let filters = filter_values.get_or_insert_with(serde_json::Map::new);
                for (name, field) in fields(raw)? {
                    let name = name.to_ascii_lowercase();
                    if matches!(
                        name.as_str(),
                        "platform"
                            | "type"
                            | "status"
                            | "group"
                            | "search"
                            | "privacy_mode"
                            | "subscription_tier"
                            | "expiry_status"
                    ) && field.get() != "null"
                    {
                        let text: String =
                            serde_json::from_str(field.get()).map_err(|_| invalid())?;
                        filters.insert(name, text.into());
                    }
                }
            }
            field @ ("credentials" | "extra") => {
                let map: Option<serde_json::Map<String, Value>> =
                    serde_json::from_str(value).map_err(|_| invalid())?;
                if let Some(mut map) = map {
                    if field == "credentials" {
                        decoded.credentials.take(&mut map)?;
                    } else {
                        super::capacity::take_bulk(&mut map, &mut decoded.metadata.extra);
                        super::openai_ws::take_bulk_transport(
                            &mut map,
                            &mut decoded.metadata.extra,
                        )?;
                        for key in [
                            super::openai_ws::COMPACT_MODE,
                            super::openai_image_sizes::KEY,
                        ]
                        .into_iter()
                        .chain(super::openai_ws::CODEX_CLIENT_FLAGS)
                        {
                            if let Some(value) = map.remove(key) {
                                decoded.metadata.extra.insert(key.into(), value);
                            }
                        }
                    }
                    decoded.openai.decode(field, map)?;
                }
            }
            "name" if value != "null" => {
                let name: String = serde_json::from_str(value).map_err(|_| invalid())?;
                decoded.metadata.name = (!name.is_empty()).then_some(name);
            }
            "proxy_id" => {
                let proxy: Option<String> = serde_json::from_str(value).map_err(|_| invalid())?;
                decoded.metadata.proxy =
                    Some(proxy.as_deref().unwrap_or_default().trim().to_owned());
            }
            "upstream_billing_probe_enabled" => {
                decoded.metadata.probe = serde_json::from_str(value).map_err(|_| invalid())?;
            }
            _ => {}
        }
    }
    if decoded
        .settings
        .status
        .as_deref()
        .is_some_and(|s| !matches!(s, "active" | "inactive" | "error"))
    {
        return Err(Error::Bad(
            "Invalid request: Key: 'BulkUpdateAccountsRequest.Status' Error:Field validation for 'Status' failed on the 'oneof' tag",
        ));
    }
    decoded.openai.normalize()?;
    decoded.filters = filter_values
        .map(|map| serde_json::from_value(Value::Object(map)))
        .transpose()
        .map_err(|_| invalid())?;
    Ok(decoded)
}

struct Saved {
    ids: Vec<String>,
    groups: Option<Vec<String>>,
    inherited: usize,
}

async fn save(
    store: &Store,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    mut request: Request,
) -> Result<Saved> {
    if request.rate.as_ref().is_some_and(|r| r.negative) {
        return Err(Error::Bad("rate_multiplier must be >= 0"));
    }
    let mut ids: Vec<_> = request
        .account_ids
        .unwrap_or_default()
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect();
    if ids.is_empty() && request.filters.is_none() {
        return Err(Error::Bad("account_ids or filters is required"));
    }
    let groups = request.group_ids.map(|values| {
        values
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect::<Vec<_>>()
    });
    let mut settings = request.settings;
    if !settings.requested()
        && !request.metadata.requested()
        && request.rate.is_none()
        && groups.is_none()
        && !request.openai.requested()
        && !request.credentials.requested()
    {
        return Err(Error::Bad("No updates provided"));
    }
    if ids.is_empty()
        && let Some(filters) = request.filters
    {
        ids = filters.bulk_ids(&mut tx, &store.1).await?;
    }
    let mut inherited = 0;
    if !ids.is_empty() {
        if let Some(targets) = &groups {
            super::bulk_groups::validate(&mut tx, targets).await?;
        }
        if request.openai.requested() {
            inherited = request
                .openai
                .apply(
                    &mut tx,
                    &store.1,
                    &ids,
                    settings.requested()
                        || groups.is_some()
                        || request.rate.is_some()
                        || request.metadata.requested()
                        || request.credentials.requested(),
                )
                .await?;
        }
        request.metadata.validate(&mut tx, &ids).await?;
        // Ignore a nonpositive load factor before deciding whether a write is needed.
        // A no-op must not refresh updated_at, weekly projections or scheduler events.
        settings.prepare_bulk()?;
        let live = if request.rate.is_some()
            || settings.requested()
            || request.openai.requested()
            || request.metadata.requested()
            || request.credentials.requested()
        {
            live_ids(&mut tx, &ids, request.credentials.requested()).await?
        } else {
            Vec::new()
        };
        if request.credentials.requested() {
            request.credentials.apply(&mut tx, &store.1, &live).await?;
        }
        if let Some(rate) = request.rate {
            rate.apply(&mut tx, &store.1, &live).await?;
        }
        for id in &live {
            request.metadata.apply(&mut tx, store, id).await?;
            if !settings.update(&mut tx, &store.1, id).await? {
                // A live identity without its settings indicates an incomplete account import.
                return Err(Error::Storage);
            }
        }
        if !live.is_empty() {
            notify_bulk_change(&mut tx, &ids).await?;
        }
    }
    tx.commit().await?;
    Ok(Saved {
        ids,
        groups,
        inherited,
    })
}

async fn live_ids(
    db: &mut sqlx::SqliteConnection,
    ids: &[String],
    check_credentials: bool,
) -> Result<Vec<String>> {
    let unique = ids
        .iter()
        .map(|raw| proxies::database_uuid(raw).ok_or(Error::Storage))
        .collect::<Result<BTreeSet<_>>>()?;
    let targets = serde_json::to_string(&unique).map_err(|_| Error::Storage)?;
    let live_ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM managed_upstream_accounts WHERE deleted_at IS NULL
         AND id IN (SELECT value FROM json_each(?)) ORDER BY id",
    )
    .bind(&targets)
    .fetch_all(&mut *db)
    .await?;
    // Unknown IDs retain the original receipt contract. A retired account in a
    // credential update must not silently turn the request into a partial write.
    if check_credentials && live_ids.len() < unique.len() {
        let archived: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM upstream_accounts a WHERE a.deleted_at IS NULL
             AND a.id IN (SELECT value FROM json_each(?))
             AND NOT EXISTS(SELECT 1 FROM managed_upstream_accounts m WHERE m.id=a.id))",
        )
        .bind(&targets)
        .fetch_one(&mut *db)
        .await?;
        if archived {
            return Err(Error::AccountNotFound);
        }
    }
    Ok(live_ids)
}

async fn restricted(
    store: &Store,
    actor: &AdminCredential,
    initial: &ScopedKeyPolicy,
    bytes: &[u8],
) -> axum::response::Result<Response> {
    use super::edit::scoped;
    let mut fields = scoped::fields(bytes)?;
    let ids: Vec<Option<String>> = fields
        .remove("account_ids")
        .and_then(|v| serde_json::from_str(v.get()).ok())
        .filter(|s: &Vec<Option<String>>| (1..=100).contains(&s.len()))
        .ok_or(Error::Bad("请明确指定 1 至 100 个账户 ID"))?;
    if fields.is_empty() || fields.contains_key("filters") {
        return Err(Error::Bad("受限批量更新须明确指定账户及修改字段").into());
    }
    let mut unique = Vec::new();
    for id in ids {
        let id = id
            .filter(|s| !s.is_empty())
            .ok_or(Error::Bad("账户 ID 无效"))?;
        if !unique.contains(&id) {
            unique.push(id);
        }
    }
    let patch = scoped::Patch::parse(&fields);
    let mut succeeded = Vec::new();
    let mut failed = Vec::new();
    let mut results = Vec::new();
    for id in unique {
        let result = match &patch {
            Err(e) => Err(e.clone()),
            Ok(patch) => {
                match super::write_access(store, actor, ScopedPermission::AccountBulkEdit).await {
                    Ok((tx, current)) => {
                        let policies = [Some(initial), current.as_ref()]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>();
                        patch.apply(store, tx, &id, &policies).await
                    }
                    Err(err) => {
                        // Earlier accounts have already committed. Retain their results if
                        // this key is revoked or its write permission changes mid-batch.
                        match axum::response::Result::<()>::Err(err)
                            .into_response()
                            .status()
                        {
                            StatusCode::UNAUTHORIZED
                            | StatusCode::FORBIDDEN
                            | StatusCode::LOCKED => Err(Error::Denied),
                            _ => Err(Error::Storage),
                        }
                    }
                }
            }
        };
        match result {
            Ok(_) => {
                results.push(json!({"account_id":id,"success":true}));
                succeeded.push(id);
            }
            Err(e) => {
                let message = match scoped::public_error(e) {
                    Error::Bad(s) | Error::ProxyFailure(_, _, s) => s,
                    _ => "账户服务暂不可用",
                };
                results.push(json!({"account_id":id,"success":false,"error":message}));
                failed.push(id);
            }
        }
    }
    Ok(proxies::success(
        json!({"success":succeeded.len(),"failed":failed.len(),
        "success_ids":succeeded,"failed_ids":failed,"results":results}),
    ))
}

pub(super) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> axum::response::Result<Response> {
    let (tx, policy) =
        super::write_access(&store, &actor, ScopedPermission::AccountBulkEdit).await?;
    let bytes = proxies::body_bytes(body)?;
    if let Some(policy) = policy {
        tx.commit().await.map_err(Error::from)?;
        return restricted(&store, &actor, &policy, &bytes).await;
    }
    let request = decode(&bytes)?;
    let Saved {
        ids,
        groups,
        inherited,
    } = save(&store, tx, request).await.map_err(|e| match e {
        Error::Storage => {
            Error::ProxyFailure(StatusCode::INTERNAL_SERVER_ERROR, "", "internal error")
        }
        other => other,
    })?;
    let mut result = if let Some(targets) = groups {
        super::bulk_groups::apply(&store, &actor, ids, &targets).await?
    } else {
        // The original service reports each input once even if SQL matched no live row.
        let results: Vec<_> = ids
            .iter()
            .map(|id| json!({"account_id":id,"success":true}))
            .collect();
        json!({"success":ids.len(),"failed":0,"success_ids":ids,"failed_ids":[],"results":results})
    };
    if inherited > 0 {
        result["long_context_inherited_count"] = inherited.into();
    }
    Ok(proxies::success(result))
}
