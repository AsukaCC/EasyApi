use super::{Error, Result, account_id, crypto, dispatch::retired, dto::PrivateFields};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    extract::{Path, RawQuery, State},
    http::StatusCode,
    response::Response,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

mod cache;
mod discovery;
pub(super) mod fingerprint;
mod grok;
mod preview;
mod registry;
mod sync;
pub(super) use cache::model_map;
pub(crate) use discovery::CatalogLoads;
pub(crate) use discovery::check_destination;
pub(super) use discovery::{
    ClientError, destination_addresses, model_client, model_list_limit, openai_endpoint,
};
pub(super) use preview::preview;
pub(super) use sync::sync;

pub(super) async fn authorize_sync(
    db: &mut sqlx::SqliteConnection,
    actor: &AdminCredential,
) -> Result<()> {
    let owner = actor
        .actor_on(db, ScopedPermission::FullAccess)
        .await
        .map_err(Error::Authorization)?;
    proxies::require_acknowledgement(db, &owner).await
}

// domain.DefaultAntigravityModelMapping in EasySub2api 385a740 (MIT).
pub(super) static ANTIGRAVITY_ALIASES: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("antigravity-default-mapping.json"))
        .expect("pinned Antigravity model aliases")
});

// Serialized from the five platform packages at upstream 385a740.
static DEFAULTS: LazyLock<BTreeMap<String, Vec<Value>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("default-models.json")).expect("pinned model catalogs")
});

pub(crate) fn claude_effort_id(lower: &str) -> &str {
    let id = lower.strip_prefix("models/").unwrap_or(lower);
    let id = id.split_once('/').map_or(id, |(_, rest)| rest.trim());
    let id = id.strip_prefix("models/").unwrap_or(id);
    let id = id.strip_prefix("anthropic.").unwrap_or(id);
    let id = id.strip_suffix("-thinking").unwrap_or(id);
    let id = if id == "claude-haiku-5.5" {
        "claude-haiku-5-5"
    } else {
        id
    };
    id.rsplit_once('-')
        .filter(|(_, s)| s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()))
        .map_or(id, |(family, _)| family)
}

pub(crate) fn default_model_rows(platform: &str) -> &[Value] {
    DEFAULTS.get(platform).unwrap_or(&DEFAULTS["anthropic"])
}

/// A present platform with no names has schedulable accounts and uses the fallback catalog.
pub(crate) async fn group_catalog(
    db: &mut sqlx::SqliteConnection,
    keys: &crate::auth::keys::Keys,
    group: &str,
    platform: &str,
) -> Result<BTreeMap<String, std::collections::BTreeSet<String>>> {
    use futures_util::TryStreamExt;
    let mut catalogs = BTreeMap::<String, std::collections::BTreeSet<String>>::new();
    let mut openai_passthrough = false;
    let mut rows = sqlx::query_as::<_, (String, String, Option<Vec<u8>>)>(
        "SELECT a.platform,a.id,d.envelope FROM upstream_account_groups ag
         JOIN managed_upstream_accounts a ON a.id=ag.account_id
         LEFT JOIN upstream_account_data d ON d.account_id=a.id
         WHERE ag.group_id=?1 AND a.platform=?2
         AND a.deleted_at IS NULL AND (d.account_id IS NULL OR (d.status='active' AND d.schedulable=1 AND d.fingerprint_cooldown_until_us IS NULL
         AND coalesce(d.temp_unschedulable_until,0)<=unixepoch()
         AND coalesce(d.overload_until,0)<=unixepoch()
         AND coalesce(d.rate_limit_reset_at,0)<=unixepoch()
         AND (d.auto_pause=0 OR d.expires_at IS NULL OR d.expires_at>unixepoch())))",
    )
    .bind(group)
    .bind(platform)
    .fetch(db);
    while let Some((family, id, envelope)) = rows.try_next().await? {
        let names = catalogs.entry(family.clone()).or_default();
        let private = crypto::open(keys, &id, envelope.as_deref().ok_or(Error::Storage)?)?;
        if family == "openai" && passthrough(&private) {
            openai_passthrough = true;
        }
        names.extend(
            model_map(private.credentials.get("model_mapping"))
                .into_iter()
                .filter(|(name, target)| !retired(name) && !retired(target))
                .map(|(name, _)| name),
        );
    }
    if openai_passthrough && let Some(names) = catalogs.get_mut("openai") {
        names.clear();
    }
    Ok(catalogs)
}

pub(super) async fn read(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    RawQuery(query): RawQuery,
) -> axum::response::Result<Response> {
    let (id, row) = ModelAccount::for_picker(&store, &actor, &raw).await?;
    let direct = form_urlencoded::parse(query.as_deref().unwrap_or("").as_bytes())
        .find(|(k, _)| k == "direct")
        .is_some_and(|(_, v)| v == "true");
    let mut private = crypto::open(&store.1, &id, &row.envelope)?;
    if row.platform == "openai" && matches!(row.kind.as_str(), "apikey" | "upstream") {
        if let Some(cached) =
            cache::openai_picker(&private, &row.kind, direct, false, &DEFAULTS["openai"])
        {
            return Ok(proxies::success(Value::Array(cached)));
        }
        let discovered = if let Some(hash) =
            cache::config_hash(&row.platform, &row.kind, &private.credentials)
        {
            discovery::load(&store, &id, hash, row.proxy_id, direct).await
        } else {
            Ok(())
        };
        // Discovery may outlive a group assignment or key revocation.
        let (_, row) = ModelAccount::for_picker(&store, &actor, &id).await?;
        discovered?;
        private = crypto::open(&store.1, &id, &row.envelope)?;
        return Ok(proxies::success(configured_models(
            &row.platform,
            &row.kind,
            &private,
            direct,
        )));
    }
    Ok(proxies::success(configured_models(
        &row.platform,
        &row.kind,
        &private,
        direct,
    )))
}

#[derive(sqlx::FromRow, PartialEq)]
struct ModelAccount {
    platform: String,
    kind: String,
    envelope: Vec<u8>,
    proxy_id: Option<String>,
}
impl ModelAccount {
    fn by_id(id: &str) -> sqlx::QueryBuilder<'_, sqlx::Sqlite> {
        let mut query = sqlx::QueryBuilder::new(
            "SELECT a.platform,a.account_type kind,d.envelope,a.proxy_id
            FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
            WHERE a.deleted_at IS NULL AND a.id=",
        );
        query.push_bind(id);
        query
    }

    async fn for_picker(
        store: &Store,
        actor: &AdminCredential,
        raw: &str,
    ) -> axum::response::Result<(String, Self)> {
        use super::list::scoped;
        let mut tx = store.0.begin().await.map_err(Error::from)?;
        let policy =
            super::list::read_policy(&mut tx, actor, ScopedPermission::AccountRead).await?;
        let (id, row) = if let Some(policy) = policy {
            let id = account_id(raw).map_err(|_| scoped::MISSING)?;
            let mut query = Self::by_id(&id);
            let policy = serde_json::to_string(&policy).map_err(|_| Error::Storage)?;
            scoped::restrict(&mut query, &policy, "");
            let row = query
                .build_query_as()
                .fetch_optional(&mut *tx)
                .await
                .map_err(Error::from)?
                .ok_or(scoped::MISSING)?;
            (id, row)
        } else {
            let id = account_id(raw)?;
            let row = Self::load(&mut tx, &id).await?;
            (id, row)
        };
        tx.commit().await.map_err(Error::from)?;
        Ok((id, row))
    }

    async fn load(db: &mut sqlx::SqliteConnection, id: &str) -> Result<Self> {
        Self::by_id(id)
            .build_query_as()
            .fetch_optional(db)
            .await?
            .ok_or(Error::ProxyFailure(
                StatusCode::NOT_FOUND,
                "",
                "Account not found",
            ))
    }
}

pub(super) fn passthrough(private: &PrivateFields) -> bool {
    private
        .extra
        .as_ref()
        .and_then(|m| {
            m.get("openai_passthrough")
                .and_then(Value::as_bool)
                .or_else(|| m.get("openai_oauth_passthrough").and_then(Value::as_bool))
        })
        .unwrap_or(false)
}

fn configured_models(platform: &str, kind: &str, private: &PrivateFields, direct: bool) -> Value {
    if !super::managed_platform(platform) {
        return Value::Null;
    }
    let defaults = &DEFAULTS["openai"];
    let passthrough = passthrough(private);
    if let Some(models) = cache::openai_picker(private, kind, direct, passthrough, defaults) {
        return Value::Array(models);
    }
    if direct || passthrough {
        return json!(defaults);
    }
    let Some(mapping) = private
        .credentials
        .get("model_mapping")
        .and_then(Value::as_object)
    else {
        return json!(defaults);
    };
    if !mapping.values().any(Value::is_string) {
        return json!(defaults);
    }
    let mut rows = Vec::new();
    for (id, target) in mapping {
        let Some(target) = target.as_str() else {
            continue;
        };
        if retired(id) || retired(target) {
            continue;
        }
        if let Some(default) = defaults.iter().find(|m| m["id"] == id.as_str()) {
            rows.push(default.clone());
            continue;
        }
        rows.push(json!({"id":id,"object":"model","type":"model","display_name":id,"created":0,"owned_by":""}));
    }
    if rows.is_empty() {
        Value::Null
    } else {
        Value::Array(rows)
    }
}
