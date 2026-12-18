//! Restore the active child recorded by the source snapshot alongside an explicitly imported parent.
use super::fallback::{ProxyPolicy, Route, Routes};
use super::{Error, Origin, Result, Store, crypto};
use crate::accounts::{
    dto::{Object, PrivateFields},
    legacy_reasons, record_change, weekly,
};
#[cfg(feature = "legacy-postgres")]
use crate::proxies;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use uuid::Uuid;

const UNAVAILABLE: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "MIGRATION_SHADOW_SNAPSHOT_REQUIRED",
    "A candidate built with linked account metadata is required",
);
const CONFLICT: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "MIGRATION_SHADOW_CONFLICT",
    "Linked account configuration or binding conflicts with the candidate",
);

#[derive(Deserialize, Serialize)]
struct Profile {
    child: Uuid,
    parent: Uuid,
    dimension: String,
    name: String,
    notes: Option<String>,
    models: Object,
    extra: Option<Object>,
    concurrency: i64,
    priority: i64,
    rate: serde_json::Number,
    expires: Option<i64>,
    auto_pause: bool,
    updated_us: i64,
}

#[derive(Deserialize, Serialize)]
struct Archived {
    profile: Profile,
    proxy: Option<Route>,
    fallback: Option<Route>,
    proxy_policy: Option<ProxyPolicy<Route>>,
    fallback_policy: Option<ProxyPolicy<Route>>,
    #[serde(default)]
    unresolved: bool,
}

fn context(source: Uuid, parent: Uuid, child: Uuid) -> String {
    format!("linked-shadow/{source}/{parent}/{child}")
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub async fn archive_linked_shadow(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
        raw: &[u8],
    ) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Input {
            #[serde(flatten)]
            profile: Profile,
            proxy: Option<proxies::MigrationProxy>,
            fallback: Option<proxies::MigrationProxy>,
            proxy_policy: Option<ProxyPolicy<proxies::MigrationProxy>>,
            fallback_policy: Option<ProxyPolicy<proxies::MigrationProxy>>,
            #[serde(default)]
            unresolved: bool,
        }
        let row: Input = serde_json::from_slice(raw)
            .map_err(|_| anyhow::anyhow!("invalid linked account metadata"))?;
        let tag = |p| Route::from_proxy(&self.1, p);
        let (child, parent) = (row.profile.child, row.profile.parent);
        let archived = Archived {
            profile: row.profile,
            proxy: row.proxy.map(tag),
            fallback: row.fallback.map(tag),
            proxy_policy: row.proxy_policy.map(|p| p.tagged(&self.1)),
            fallback_policy: row.fallback_policy.map(|p| p.tagged(&self.1)),
            unresolved: row.unresolved,
        };
        let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&archived)?);
        let aad = context(source, parent, child);
        let envelope = crypto::seal_bytes(&self.1, &aad, &bytes)
            .map_err(|_| anyhow::anyhow!("cannot encrypt linked account metadata"))?;
        let saved:Vec<u8>=sqlx::query_scalar("INSERT INTO legacy_spark_shadows(source_account_id,source_parent_id,envelope)
            SELECT account_id,parent_account_id,? FROM legacy_account_kinds WHERE account_id=? AND parent_account_id=?
            RETURNING envelope").bind(envelope).bind(child.to_string()).bind(parent.to_string()).fetch_one(db).await?;
        let restored: Archived = crypto::open_json(&self.1, &aad, &saved)
            .map_err(|_| anyhow::anyhow!("cannot verify linked account metadata"))?;
        anyhow::ensure!(
            *bytes == serde_json::to_vec(&restored)?,
            "linked account readback differs"
        );
        Ok(())
    }
}

async fn proxy(
    db: &mut SqliteConnection,
    store: &Store,
    route: Option<&Route>,
    policy: Option<&ProxyPolicy<Route>>,
) -> Result<Option<String>> {
    let Some(route) = route else {
        return if policy.is_none() {
            Ok(None)
        } else {
            Err(CONFLICT)
        };
    };
    let id = route.resolve(db, &store.1).await?.ok_or(CONFLICT)?;
    if let Some(policy) = policy
        && !policy.matches(db, &store.1, &id).await?
    {
        return Err(CONFLICT);
    }
    Ok(Some(id))
}

pub(super) async fn restore(
    db: &mut SqliteConnection,
    store: &Store,
    origin: &Origin,
    parent_target: &str,
    preflight: bool,
) -> Result<Option<Value>> {
    let source = origin.source_id;
    let parent = origin.source_account_id;
    let has_source: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM legacy_spark_shadow_manifest WHERE source_id=?)",
    )
    .bind(source.to_string())
    .fetch_one(&mut *db)
    .await?;
    if !has_source || !origin.has_group_snapshot(db).await? {
        return Err(UNAVAILABLE);
    }
    // Start from the source identity inventory so a missing staging row fails closed.
    let row:Option<(String,Option<Vec<u8>>)>=sqlx::query_as("SELECT k.account_id,s.envelope FROM legacy_account_kinds k
        LEFT JOIN legacy_spark_shadows s ON s.source_account_id=k.account_id AND s.source_parent_id=k.parent_account_id
        WHERE k.parent_account_id=? AND NOT EXISTS(SELECT 1 FROM legacy_account_deletions d WHERE d.account_id=k.account_id)")
        .bind(parent.to_string()).fetch_optional(&mut *db).await?;
    let Some((child_id, envelope)) = row else {
        return Ok(None);
    };
    let child = Uuid::parse_str(&child_id).map_err(|_| Error::Storage)?;
    let archived: Archived = crypto::open_json(
        &store.1,
        &context(source, parent, child),
        &envelope.ok_or(CONFLICT)?,
    )?;
    let routes = Routes {
        current: archived.proxy,
        origin: archived.fallback,
        current_policy: archived.proxy_policy,
        origin_policy: archived.fallback_policy,
        unresolved: archived.unresolved,
    };
    let p = archived.profile;
    if p.child != child
        || p.parent != parent
        || p.dimension != "spark"
        || p.models
            .keys()
            .any(|k| !crate::accounts::shadow::MODEL_FIELDS.contains(&k.as_str()))
    {
        return Err(CONFLICT);
    }
    let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM upstream_accounts a JOIN legacy_account_kinds k
        ON k.account_id=? WHERE a.id=? AND a.platform='openai' AND a.account_type='oauth' AND a.parent_account_id IS NULL
        AND a.deleted_at IS NULL AND k.platform='openai' AND k.account_type='oauth')")
        .bind(&child_id).bind(parent_target).fetch_one(&mut *db).await?;
    if !valid {
        return Err(CONFLICT);
    }
    let payload = crypto::tag(
        &store.1,
        b"linked-shadow",
        context(source, parent, child).as_bytes(),
    );
    let prior: Option<super::BoundAccount> = sqlx::query_as(
        "SELECT b.payload_tag,b.outcome,b.account_id,d.batch_id,d.row_index,a.deleted_at IS NOT NULL AS deleted
         FROM account_import_origins b JOIN upstream_accounts a ON a.id=b.account_id
         LEFT JOIN upstream_account_data d ON d.account_id=a.id
         WHERE b.source_id=? AND b.source_account_id=?")
        .bind(source.to_string()).bind(&child_id).fetch_optional(&mut *db).await?;
    if let Some(bound) = prior {
        let target = &bound.account_id;
        if bound.deleted || bound.payload_tag != payload {
            return Err(CONFLICT);
        }
        bound.verified_outcome(source, child)?;
        let intact: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM upstream_accounts WHERE id=?
            AND parent_account_id=? AND platform='openai' AND account_type='oauth' AND quota_dimension='spark')")
            .bind(target).bind(parent_target).fetch_one(&mut *db).await?;
        if !intact {
            return Err(CONFLICT);
        }
        return summary(db, store, &routes, child, target, true, preflight).await;
    }
    let occupied:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM upstream_accounts WHERE parent_account_id=? AND deleted_at IS NULL)")
        .bind(parent_target).fetch_one(&mut *db).await?;
    if occupied {
        return Err(CONFLICT);
    }
    if routes.unresolved {
        return Err(CONFLICT);
    }
    let proxy_id = proxy(
        db,
        store,
        routes.current.as_ref(),
        routes.current_policy.as_ref(),
    )
    .await?;
    let fallback = proxy(
        db,
        store,
        routes.origin.as_ref(),
        routes.origin_policy.as_ref(),
    )
    .await?;
    let rate = crate::groups::account_rate(&p.rate).ok_or(CONFLICT)?;
    let stamp = |us| {
        chrono::DateTime::from_timestamp_micros(us)
            .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
            .ok_or(CONFLICT)
    };
    let created_us: i64 = sqlx::query_scalar(
        "SELECT created_us FROM legacy_account_creation_times WHERE account_id=?",
    )
    .bind(&child_id)
    .fetch_one(&mut *db)
    .await?;
    let updated = stamp(p.updated_us)?;
    let (error_message, temp_unschedulable_reason) =
        legacy_reasons::read(db, &store.1, source, child).await?;
    let fields = PrivateFields {
        credentials: p.models,
        extra: p.extra,
        notes: p.notes,
        error_message,
        temp_unschedulable_reason,
    };
    let target = Uuid::now_v7().to_string();
    let sealed = crypto::seal(&store.1, &target, &fields)?;
    let tag = crypto::tag(
        &store.1,
        b"credentials",
        &serde_json::to_vec(&fields.credentials).map_err(|_| Error::Storage)?,
    );
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,parent_account_id,quota_dimension,proxy_id,proxy_fallback_origin_id)
        VALUES(?,?,'openai','oauth',?,'spark',?,?)").bind(&target).bind(p.name).bind(parent_target).bind(proxy_id).bind(fallback).execute(&mut *db).await?;
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,expires_at,auto_pause,created_at,updated_at,subscription_tier)
        VALUES(?1,?2,?3,?1,0,?4,?5,?6,?7,?8,?9,?10,(SELECT coalesce(subscription_tier,'') FROM upstream_account_data WHERE account_id=?11))").bind(&target).bind(sealed).bind(tag).bind(p.concurrency).bind(p.priority)
        .bind(rate).bind(p.expires).bind(p.auto_pause).bind(stamp(created_us)?).bind(&updated).bind(parent_target).execute(&mut *db).await?;
    super::export_settings::verify_new(db, &child_id, &target).await?;
    weekly::save(db, &target, fields.extra.as_ref(), &updated).await?;
    record_change(db, &target).await?;
    super::groups::restore(db, child, &target).await?;
    crate::accounts::profit_settings::import_archived(db, &child_id, &target).await?;
    crate::accounts::scheduled_tests::legacy::bind(db, source, child, &target).await?;
    let binding = json!({"source_id":source,"source_account_id":child,"account_id":target,"batch_id":target,"row_index":0});
    sqlx::query("INSERT INTO account_import_origins(source_id,source_account_id,account_id,payload_tag,outcome) VALUES(?,?,?,?,?)")
        .bind(source.to_string()).bind(&child_id).bind(&target).bind(payload).bind(json!({"migration_binding":binding}).to_string()).execute(&mut *db).await?;
    summary(db, store, &routes, child, &target, false, preflight).await
}

async fn summary(
    db: &mut SqliteConnection,
    store: &Store,
    routes: &Routes,
    child: Uuid,
    target: &str,
    already_bound: bool,
    preflight: bool,
) -> Result<Option<Value>> {
    let mut result =
        json!({"source_account_id":child,"account_id":target,"already_bound":already_bound});
    if preflight && let Some(checks) = routes.audit(db, &store.1, target).await? {
        result["proxy_routes"] = checks;
    }
    Ok(Some(result))
}

#[cfg(all(test, feature = "legacy-postgres"))]
mod tests;
