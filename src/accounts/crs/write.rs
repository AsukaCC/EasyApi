use super::sync::{Incoming, Source};
use crate::{
    Store,
    accounts::{
        Error, Result, billing_probe, bulk_openai, crypto,
        dto::{Object, PrivateFields},
        edit, header_overrides, ollama, opencode, record_change, tiers, weekly,
    },
};
use serde_json::Value;
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Current {
    platform: String,
    kind: String,
    proxy_id: Option<String>,
    envelope: Vec<u8>,
}

fn merge_fields(
    current: Option<&Current>,
    platform: &str,
    kind: &str,
    proxy: Option<&str>,
    fields: &mut PrivateFields,
    credentials: Object,
    mut extra: Object,
) -> Result<()> {
    let local = fields.extra.get_or_insert_with(Object::new);
    for key in billing_probe::MANAGED_FIELDS
        .into_iter()
        .chain(ollama::MANAGED_FIELDS)
    {
        extra.remove(key);
    }
    crate::accounts::retired_fields::discard(&mut extra);
    extra.remove("codex_fingerprint_seed");
    let same_key = credentials
        .get("api_key")
        .is_none_or(|key| Some(key) == fields.credentials.get("api_key"));
    let old_ollama =
        current.is_some_and(|c| ollama::eligible(&c.platform, &c.kind, &fields.credentials));
    let same_probe = current.is_some_and(|c| {
        c.kind == kind && c.platform == platform && c.proxy_id.as_deref() == proxy
    }) && [
        "api_key",
        "base_url",
        header_overrides::ENABLED,
        header_overrides::MAPPING,
    ]
    .iter()
    .all(|k| {
        credentials
            .get(*k)
            .is_none_or(|v| Some(v) == fields.credentials.get(*k))
    });
    fields.credentials.extend(credentials);
    local.extend(extra);
    if !billing_probe::eligible(platform, kind) {
        for key in billing_probe::MANAGED_FIELDS {
            local.remove(key);
        }
    } else {
        if !same_probe {
            local.remove("upstream_billing_probe");
        }
        if let Some(rate) = local
            .remove("upstream_billing_rate_sync_enabled")
            .and_then(|v| v.as_bool())
        {
            let enabled = local
                .get("upstream_billing_probe_enabled")
                .and_then(Value::as_bool)
                == Some(true);
            local.insert(
                "upstream_billing_rate_sync_enabled".into(),
                (enabled && rate).into(),
            );
        }
    }
    if !(old_ollama && same_key && ollama::eligible(platform, kind, &fields.credentials)) {
        ollama::clear(local);
    }
    if platform == "openai" && kind == "apikey" {
        crate::accounts::retired_fields::api_credentials(&mut fields.credentials);
        crate::accounts::retired_fields::api_extra(local);
    } else if platform == "openai" {
        bulk_openai::billing_flag(
            local
                .entry(bulk_openai::LONG_CONTEXT)
                .or_insert(false.into()),
        )?;
    }
    Ok(())
}

pub(super) async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    local: Option<&str>,
    source: Source,
    platform: &str,
    kind: &str,
    row: Incoming,
) -> Result<(String, Vec<u8>)> {
    let current:Option<Current> = match local {
        Some(id)=>Some(sqlx::query_as("SELECT a.platform,a.account_type AS kind,a.proxy_id,d.envelope FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL AND a.parent_account_id IS NULL")
            .bind(id).fetch_one(&mut *db).await?),
        None=>None,
    };
    let id = local
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
    let mut fields = match &current {
        Some(c) => crypto::open(&store.1, &id, &c.envelope)?,
        None => PrivateFields {
            credentials: Object::new(),
            extra: None,
            notes: None,
            error_message: String::new(),
            temp_unschedulable_reason: String::new(),
        },
    };
    if let Some(c) = &current {
        let changed_source = fields
            .extra
            .as_ref()
            .and_then(|e| e.get("crs_kind"))
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty() && s != row.meta.kind);
        if changed_source
            || c.platform != platform
            || (c.kind != kind
                && !(source == Source::Claude
                    && matches!(c.kind.as_str(), "oauth" | "setup-token")))
        {
            return Err(Error::Bad("conflicting CRS account identity"));
        }
        if c.kind != kind {
            let has_shadow:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE parent_account_id=? AND deleted_at IS NULL)").bind(&id).fetch_one(&mut *db).await?;
            if has_shadow {
                return Err(Error::Bad("account has a Spark shadow"));
            }
        }
    }
    let proxy = match row.proxy {
        Some(p) => p
            .resolve_crs(db, &store.1, &row.meta.name)
            .await
            .map_err(|_| Error::Bad("proxy sync failed"))?,
        None => None,
    };
    let effective_proxy = proxy
        .as_deref()
        .or_else(|| current.as_ref()?.proxy_id.as_deref());
    merge_fields(
        current.as_ref(),
        platform,
        kind,
        effective_proxy,
        &mut fields,
        row.credentials,
        row.extra,
    )?;
    let name = match row.meta.name.trim() {
        "" => format!("CRS {}", row.meta.id),
        name => name.to_owned(),
    };
    if name.chars().count() > 100 || name.contains('\0') {
        return Err(Error::Bad("invalid account name"));
    }
    if current.is_none() {
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id) VALUES(?,?,?,?,?)")
            .bind(&id).bind(name).bind(platform).bind(kind).bind(&proxy).execute(&mut *db).await?;
    } else {
        sqlx::query("UPDATE upstream_accounts SET name=?,platform=?,account_type=? WHERE id=?")
            .bind(name)
            .bind(platform)
            .bind(kind)
            .bind(&id)
            .execute(&mut *db)
            .await?;
        if let Some(p) = proxy.as_deref() {
            edit::set_proxy(db, store, &id, Some(p), platform, kind, &mut fields).await?;
        }
    }
    let status = if !row.is_active.unwrap_or(false) {
        "inactive"
    } else if row
        .status
        .as_deref()
        .unwrap_or("")
        .trim()
        .eq_ignore_ascii_case("error")
    {
        "error"
    } else {
        "active"
    };
    let concurrency = row
        .max_concurrent_tasks
        .filter(|v| source == Source::Console && *v > 0)
        .unwrap_or(3);
    let concurrency = i64::from(concurrency);
    let priority = row.priority.filter(|v| (1..=100).contains(v)).unwrap_or(50);
    let sealed = crypto::seal(&store.1, &id, &fields)?;
    let (created,stamp):(String,String) = sqlx::query_as("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,rate_units,auto_pause,concurrency,priority,status,schedulable,opencode_usage_group,ollama_usage_group,expires_at)
        VALUES(?1,?2,?3,?1,0,10000,?11,?4,?5,?6,?7,?8,?9,?10)
        ON CONFLICT(account_id) DO UPDATE SET envelope=excluded.envelope,auto_pause=CASE WHEN excluded.auto_pause=0 THEN 0 ELSE upstream_account_data.auto_pause END,credential_tag=excluded.credential_tag,concurrency=excluded.concurrency,priority=excluded.priority,status=excluded.status,schedulable=excluded.schedulable,opencode_usage_group=excluded.opencode_usage_group,ollama_usage_group=excluded.ollama_usage_group,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') RETURNING created_at,updated_at")
        .bind(&id).bind(&sealed).bind(crypto::credential_tag(&store.1,platform,kind,&fields.credentials)?)
        .bind(concurrency).bind(priority).bind(status).bind(row.schedulable.unwrap_or(false))
        .bind(opencode::usage::group(&store.1,platform,kind,&fields.credentials)).bind(ollama::group(&store.1,platform,kind,&fields.credentials))
        .bind(crate::accounts::subscription_deadline::initial(&fields.credentials, None)?)
        .bind(platform != "openai" || kind != "apikey")
        .fetch_one(&mut *db).await?;
    let tier = tiers::resolve(platform, &fields, &created);
    sqlx::query("UPDATE upstream_account_data SET subscription_tier=? WHERE account_id=?")
        .bind(tier)
        .bind(&id)
        .execute(&mut *db)
        .await?;
    weekly::save(db, &id, fields.extra.as_ref(), &stamp).await?;
    if platform == "openai" && kind == "oauth" && local.is_some() {
        let enabled = fields
            .extra
            .as_ref()
            .and_then(|e| e.get(bulk_openai::LONG_CONTEXT))
            .and_then(Value::as_bool)
            == Some(true);
        bulk_openai::propagate(db, &store.1, &id, enabled).await?;
    }
    record_change(db, &id).await?;
    Ok((id, sealed))
}
