mod legacy;
use super::{Error, Result, account_id, crypto, dto, list};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::Response,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

const DISCARDED: &[&str] = &[
    "duplicate_operation_id",
    "crs_account_id",
    "crs_kind",
    "crs_synced_at",
    "quota_used",
    "quota_daily_used",
    "quota_weekly_used",
    "quota_daily_start",
    "quota_weekly_start",
    "quota_daily_reset_at",
    "quota_weekly_reset_at",
    "model_rate_limits",
    "grok_usage_snapshot",
    "grok_billing_snapshot",
    "openai_responses_supported",
    "openai_compact_supported",
    "openai_compact_checked_at",
    "openai_compact_last_status",
    "openai_compact_last_error",
    "drive_storage_limit",
    "drive_storage_usage",
    "drive_tier_updated_at",
];

#[derive(sqlx::FromRow)]
struct Source {
    name: String,
    platform: String,
    account_type: String,
    parent_account_id: Option<String>,
    envelope: Vec<u8>,
    concurrency: i64,
}

const MIGRATION_CONFLICT: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "MIGRATION_DUPLICATE_CONFLICT",
    "The historical account or copy is unbound, or the copy operation is ambiguous",
);

struct CopyRequest {
    source: String,
    operation: Option<String>,
    existing_id: Option<String>,
}

impl CopyRequest {
    async fn resolve(
        db: &mut SqliteConnection,
        id: String,
        scope: &str,
        key: &str,
    ) -> Result<Self> {
        if key.is_empty() {
            return Ok(Self {
                source: id,
                operation: None,
                existing_id: None,
            });
        }
        // An old browser tab can retain the source UUID. Only an authoritative
        // source binding can make the old and new URLs share a receipt.
        let bindings: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
            "WITH bindings AS NOT MATERIALIZED (
                 SELECT b.account_id,b.source_account_id FROM account_import_origins b
                 JOIN legacy_account_duplicate_manifest m ON m.source_id=b.source_id
             )
             SELECT a.id,b.source_account_id FROM managed_upstream_accounts a
             LEFT JOIN bindings b ON b.account_id=a.id WHERE a.id=?1
             UNION
             SELECT b.account_id,t.account_id FROM legacy_account_creation_times t
             CROSS JOIN legacy_account_creation_manifest c
             JOIN legacy_account_duplicate_manifest m ON m.source_id=c.source_id
             LEFT JOIN bindings b ON b.source_account_id=t.account_id
             WHERE t.account_id=?1 AND NOT EXISTS(
                 SELECT 1 FROM legacy_account_deletions d WHERE d.account_id=t.account_id)
             LIMIT 2",
        )
        .bind(&id)
        .fetch_all(&mut *db)
        .await?;
        let digest = |source: &str| {
            hex::encode(Sha256::digest(format!(
                "admin.accounts.duplicate\0{scope}\0{source}\0{key}"
            )))
        };
        let mut historical = None;
        let source = match bindings.as_slice() {
            [] | [(Some(_), None)] => id,
            [(Some(target), Some(old))] => {
                let matches: Vec<Option<String>> = sqlx::query_scalar(
                    "SELECT a.id FROM legacy_account_duplicates d
                     CROSS JOIN legacy_account_duplicate_manifest m
                     LEFT JOIN account_import_origins b ON b.source_id=m.source_id AND b.source_account_id=d.account_id
                     LEFT JOIN managed_upstream_accounts a ON a.id=b.account_id
                     WHERE d.operation_id=? AND a.deleted_at IS NULL LIMIT 2",
                ).bind(digest(old)).fetch_all(&mut *db).await?;
                historical = match matches.as_slice() {
                    [] => None,
                    [Some(account)] => Some(account.clone()),
                    _ => return Err(MIGRATION_CONFLICT),
                };
                target.clone()
            }
            _ => return Err(MIGRATION_CONFLICT),
        };
        let operation = digest(&source);
        let native: Option<String> = sqlx::query_scalar(
            "SELECT id FROM managed_upstream_accounts WHERE duplicate_operation_id=? AND deleted_at IS NULL",
        ).bind(&operation).fetch_optional(&mut *db).await?;
        if let (Some(a), Some(b)) = (&historical, &native)
            && a != b
        {
            return Err(MIGRATION_CONFLICT);
        }
        Ok(Self {
            source,
            operation: Some(operation),
            existing_id: historical.or(native),
        })
    }
}

async fn copy(db: &mut SqliteConnection, store: &Store, request: &CopyRequest) -> Result<Value> {
    if let Some(id) = &request.existing_id {
        return list::detail(db, store, id).await;
    }
    let source = &request.source;
    let operation = request.operation.as_deref();
    let row = sqlx::query_as::<_, Source>(
        "SELECT a.name,a.platform,a.account_type,a.parent_account_id,d.envelope,d.concurrency
         FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.id=? AND a.deleted_at IS NULL",
    )
    .bind(source)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::AccountNotFound)?;
    if row.parent_account_id.is_some() {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "ACCOUNT_DUPLICATE_SHADOW_UNSUPPORTED",
            "linked credential shadow accounts cannot be duplicated; duplicate the parent account instead",
        ));
    }
    if !matches!(
        row.account_type.as_str(),
        "apikey" | "upstream" | "bedrock" | "service_account"
    ) {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "ACCOUNT_DUPLICATE_CREDENTIAL_TYPE_UNSUPPORTED",
            "accounts with rotating or unsupported credential types cannot be duplicated",
        ));
    }
    let mut fields = crypto::open(&store.1, source, &row.envelope)?;
    fields.error_message.clear();
    fields.temp_unschedulable_reason.clear();
    super::header_overrides::normalize(&mut fields.credentials)
        .map_err(|m| Error::ProxyFailure(StatusCode::BAD_REQUEST, "INVALID_HEADER_OVERRIDE", m))?;
    super::opencode::normalize(&mut fields.credentials).map_err(Error::OpenCodeRules)?;
    if row.platform == "opencode_go" {
        super::opencode::validate(&row.account_type, &fields.credentials)
            .map_err(super::opencode::invalid)?;
    }
    if row.platform == "typesafe" && row.account_type != "apikey" {
        return Err(Error::Bad(
            "typesafe accounts only support apikey credentials",
        ));
    }
    super::bulk_openai::prepare_billing_flag(&row.platform, &mut fields.extra)?;
    if let Some(extra) = &mut fields.extra {
        for key in DISCARDED
            .iter()
            .chain(super::scheduling_threshold::ANTHROPIC_USAGE_FIELDS)
            .chain(super::scheduling_threshold::CODEX_USAGE_FIELDS)
        {
            extra.remove(*key);
        }
        dto::clear_imported_probe_state(extra);
        super::quota::prepare(extra, std::time::SystemTime::now().into())?;
    }
    let concurrency = super::protection::prepare_new(
        &row.platform,
        &row.account_type,
        &mut fields.extra,
        row.concurrency,
    )?;
    let id = uuid::Uuid::now_v7().to_string();
    const SUFFIX: &str = " (Copy)";
    let name = row
        .name
        .trim()
        .chars()
        .take(100 - SUFFIX.len())
        .collect::<String>()
        + SUFFIX;
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id,duplicate_operation_id)
                 SELECT ?,?,platform,account_type,coalesce(proxy_fallback_origin_id,proxy_id),? FROM managed_upstream_accounts WHERE id=?")
        .bind(&id).bind(name).bind(operation).bind(source).execute(&mut *db).await?;
    let stamp: String = sqlx::query_scalar("INSERT INTO upstream_account_data
        (account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,expires_at,auto_pause,load_factor,schedulable)
        SELECT ?1,?2,?3,?1,0,?5,priority,rate_units,expires_at,auto_pause,load_factor,0
        FROM upstream_account_data WHERE account_id=?4 RETURNING updated_at")
        .bind(&id).bind(crypto::seal(&store.1,&id,&fields)?)
        .bind(crypto::credential_tag(&store.1,&row.platform,&row.account_type,&fields.credentials)?)
        .bind(source).bind(concurrency).fetch_one(&mut *db).await?;
    sqlx::query("UPDATE upstream_account_data SET subscription_tier=?,opencode_usage_group=?,ollama_usage_group=? WHERE account_id=?")
        .bind(super::tiers::resolve(&row.platform, &fields, &stamp))
            .bind(super::opencode::usage::group(&store.1,&row.platform,&row.account_type,&fields.credentials))
            .bind(super::ollama::group(&store.1,&row.platform,&row.account_type,&fields.credentials))
        .bind(&id)
        .execute(&mut *db)
        .await?;
    let groups:Vec<String> = sqlx::query_scalar("INSERT INTO upstream_account_groups(account_id,group_id,priority)
        SELECT ?,b.group_id,b.priority FROM upstream_account_groups b JOIN managed_groups g ON g.id=b.group_id
        WHERE b.account_id=? AND g.deleted_at IS NULL RETURNING group_id")
        .bind(&id).bind(source).fetch_all(&mut *db).await?;
    super::record_change(db, &id).await?;
    if !groups.is_empty() {
        sqlx::query("INSERT INTO account_scheduler_events(event_type,account_id,payload) VALUES('account_groups_changed',?,?)")
            .bind(&id).bind(json!({"group_ids":groups}).to_string()).execute(&mut *db).await?;
    }
    list::detail(db, store, &id).await
}

pub(super) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    headers: HeaderMap,
) -> axum::response::Result<Response> {
    let permission = ScopedPermission::FullAccess;
    let (mut tx, owner, _) = super::create::create_access(&store, &actor, permission).await?;
    let source = account_id(&raw)?;
    let key = proxies::create_key(&headers)?;
    let scoped = matches!(actor, AdminCredential::Key(_));
    let scope = if scoped {
        owner.clone()
    } else {
        format!("admin:{owner}")
    };
    if let Some((data, header)) =
        legacy::lookup(&store, &mut tx, &scope, &source, key, scoped).await?
    {
        tx.commit().await.map_err(Error::from)?;
        let mut response = proxies::success(data);
        response
            .headers_mut()
            .insert(header, HeaderValue::from_static("true"));
        return Ok(response);
    }
    let request = CopyRequest::resolve(&mut tx, source.clone(), &scope, key).await?;
    let result = proxies::create_once_on(
        &store,
        tx,
        &owner,
        key,
        proxies::Creation::AccountDuplicate { scoped },
        &request.source,
        async |db| Ok((copy(db, &store, &request).await?, ())),
    )
    .await;
    let (reply, created) = match result {
        Ok(result) => result,
        Err(
            error @ (Error::ImportInProgress(_)
            | Error::ProxyFailure(_, "IDEMPOTENCY_STORE_UNAVAILABLE", _)),
        ) => {
            if !key.is_empty() {
                let mut tx = store.0.begin().await.map_err(Error::from)?;
                let (current, _) =
                    super::create::receipt_access_on(&mut tx, &actor, permission).await?;
                if current != owner {
                    return Err(Error::Denied.into());
                }
                if let Ok(retry) = CopyRequest::resolve(&mut tx, source, &scope, key).await
                    && retry.source == request.source
                    && let Some(id) = retry.existing_id
                    && let Ok(data) = list::detail(&mut tx, &store, &id).await
                {
                    tx.commit().await.map_err(Error::from)?;
                    let mut response = proxies::success(data);
                    response
                        .headers_mut()
                        .insert("x-idempotency-recovered", HeaderValue::from_static("true"));
                    return Ok(response);
                }
            }
            return Err(error.into());
        }
        Err(error) => return Err(error.into()),
    };
    let mut response = proxies::success(reply);
    if created.is_none() {
        response
            .headers_mut()
            .insert("x-idempotency-replayed", HeaderValue::from_static("true"));
    }
    Ok(response)
}
