use super::{Error, Result, crypto, list::Filters};
use crate::{Store, proxies};
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::QueryBuilder;
use std::collections::HashSet;

const MAX_ROWS: usize = 10_000;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const COLUMNS: &str = "SELECT a.id,a.name,a.platform,a.account_type,a.parent_account_id IS NOT NULL AS shadow,a.proxy_id,d.envelope,d.concurrency,d.priority,d.rate_units,d.expires_at,d.auto_pause";

fn options(pairs: &[(String, String)]) -> Result<(Vec<String>, bool)> {
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    let mut has_selection = false;
    let mut include = None;
    for (k, value) in pairs {
        match k.as_str() {
            "ids" => {
                has_selection = true;
                for raw in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let id =
                        uuid::Uuid::parse_str(raw).map_err(|_| Error::Bad("invalid account id"))?;
                    if seen.insert(id) {
                        ids.push(id.to_string());
                    }
                }
            }
            "include_proxies" if include.is_none() => {
                include = Some(match value.trim().to_ascii_lowercase().as_str() {
                    "" | "1" | "true" | "on" | "yes" => true,
                    "0" | "false" | "off" | "no" => false,
                    _ => return Err(Error::Bad("invalid include_proxies")),
                });
            }
            "platform" | "type" | "status" | "group" | "search" | "privacy_mode"
            | "expiry_status" | "subscription_tier" | "sort_by" | "sort_order" | "page"
            | "page_size" | "limit" | "timezone" => (),
            _ => return Err(Error::Bad("unsupported export query parameter")),
        }
    }
    // A malformed explicit selection must never silently turn into an all-accounts backup.
    if has_selection && ids.is_empty() {
        return Err(Error::Bad("empty account selection"));
    }
    Ok((ids, include.unwrap_or(true)))
}

#[derive(Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Format {
    #[serde(skip)]
    Legacy,
    Config,
    Original,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    account_ids: Vec<uuid::Uuid>,
    format: Format,
}

pub(super) async fn selected(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    selection: Selection,
) -> Result<Value> {
    if selection.account_ids.is_empty() || selection.account_ids.len() > MAX_ROWS {
        return Err(Error::Bad("Invalid account selection size"));
    }
    let mut seen = HashSet::new();
    let ids = selection
        .account_ids
        .into_iter()
        .filter(|id| seen.insert(*id))
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    let query = selected_query(&ids, selection.format)?;
    encode(store, db, query, selection.format, false, ids.len()).await
}

fn selected_query(ids: &[String], format: Format) -> Result<QueryBuilder<'_, sqlx::Sqlite>> {
    let mut q = QueryBuilder::new(COLUMNS);
    q.push(" FROM json_each(")
        .push_bind(serde_json::to_string(ids).map_err(|_| Error::Storage)?)
        .push(
            ") sel JOIN upstream_accounts a ON a.id=sel.value
               JOIN upstream_account_data d ON d.account_id=a.id WHERE a.deleted_at IS NULL",
        );
    if format != Format::Legacy {
        q.push(" AND a.platform='openai' AND a.account_type IN ('oauth','apikey')");
    }
    q.push(" ORDER BY sel.key");
    Ok(q)
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    name: String,
    platform: String,
    account_type: String,
    shadow: bool,
    proxy_id: Option<String>,
    envelope: Vec<u8>,
    concurrency: i64,
    priority: i64,
    rate_units: i64,
    expires_at: Option<i64>,
    auto_pause: bool,
}

// Never substitute a bearer token, API key or account display name for a login.
fn original_line(fields: &super::dto::Object) -> Option<String> {
    let field = |key| fields.get(key).and_then(Value::as_str).unwrap_or_default();
    let login = match field("login_username").trim() {
        "" => field("email").trim(),
        login => login,
    };
    let password = field("login_password");
    let totp = field("login_totp_secret").trim();
    if login.is_empty()
        || password.is_empty()
        || [login, password, totp]
            .iter()
            .any(|v| v.contains("----") || v.contains(['\r', '\n', '\0']))
    {
        return None;
    }
    Some(format!("{login}----{password}----{totp}"))
}

pub(super) async fn read(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    pairs: &[(String, String)],
    mut filters: Filters,
) -> Result<Value> {
    let (ids, include) = options(pairs)?;
    filters.include_historical = true;
    let query = if ids.is_empty() {
        let now = sqlx::query_scalar("SELECT unixepoch()")
            .fetch_one(&mut *db)
            .await?;
        filters.normalize_query();
        filters.resolve_privacy(db, &store.1, now).await?;
        filters.ordered(COLUMNS, db, &store.1, now, None).await?
    } else {
        selected_query(&ids, Format::Legacy)?
    };
    encode(store, db, query, Format::Legacy, include, ids.len()).await
}

async fn encode(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    mut query: QueryBuilder<'_, sqlx::Sqlite>,
    format: Format,
    include: bool,
    expected: usize,
) -> Result<Value> {
    let mut found = 0usize;
    let mut lines = Vec::new();
    let mut account_rows = Vec::new();
    let mut attached = Vec::new();
    let mut refs = HashSet::new();
    let mut size = 0usize;
    let mut skipped_shadows = 0usize;
    let mut rows = query.build_query_as::<Row>().fetch(&mut *db);
    while let Some(r) = rows.try_next().await? {
        found += 1;
        if r.shadow {
            skipped_shadows += 1;
            continue;
        }
        if format == Format::Original && r.account_type != "oauth" {
            continue;
        }
        let mut private = crypto::open(&store.1, &r.id, &r.envelope)?;
        if format == Format::Original {
            if let Some(line) = original_line(&private.credentials) {
                size += line.len() + 2;
                if size > MAX_BYTES {
                    return Err(Error::BundleTooLarge);
                }
                lines.push(line);
            }
            continue;
        }
        if format == Format::Config {
            super::portable::retain_core(
                &r.account_type,
                &mut private.credentials,
                private.extra.as_mut(),
            );
        }
        let mut item = json!({
            "name":r.name, "platform":r.platform, "type":r.account_type, "credentials":private.credentials
        });
        if format == Format::Legacy {
            item["concurrency"] = r.concurrency.into();
            item["priority"] = r.priority.into();
            item["auto_pause_on_expired"] = r.auto_pause.into();
            item["rate_multiplier"] = crate::groups::account_rate_number(r.rate_units).into();
        }
        if let Some(notes) = private.notes {
            item["notes"] = notes.into();
        }
        if let Some(e) = private.extra.filter(|o| !o.is_empty()) {
            item["extra"] = e.into();
        }
        // Explicit zero preserves a manually cleared expiry on re-import.
        item["expires_at"] = r.expires_at.unwrap_or_default().into();
        size += serde_json::to_vec(&item).map_err(|_| Error::Storage)?.len();
        if include && let Some(p) = r.proxy_id {
            refs.insert(p.clone());
            attached.push((account_rows.len(), p));
        }
        account_rows.push(item);
        if account_rows.len() + refs.len() > MAX_ROWS || size > MAX_BYTES {
            return Err(Error::BundleTooLarge);
        }
    }
    drop(rows);
    // A stale selection must never broaden the export or silently return a partial file.
    if format != Format::Legacy && found != expected {
        return Err(Error::AccountNotFound);
    }
    if format == Format::Original {
        return Ok(
            json!({"text": lines.join("\r\n"), "exported":lines.len(), "skipped":found-lines.len()}),
        );
    }
    let mut data = if format == Format::Config {
        json!({"type":super::portable::KIND,"version":1,"accounts":account_rows})
    } else {
        let stamp: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')")
            .fetch_one(&mut *db)
            .await?;
        let (tags, proxy_rows) = proxies::export_proxies(db, &store.1, &refs).await?;
        for (i, id) in attached {
            account_rows[i]["proxy_key"] = json!(tags.get(&id).ok_or(Error::Storage)?);
        }
        json!({"exported_at":stamp,"accounts":account_rows,"proxies":proxy_rows})
    };
    if skipped_shadows > 0 {
        data["skipped_shadows"] = json!(skipped_shadows);
    }
    // Include the import wrapper sent by the original UI when enforcing its 8 MiB body limit.
    if serde_json::to_vec(&data).map_err(|_| Error::Storage)?.len()
        + br#"{"data":,"skip_default_group_bind":true}"#.len()
        > MAX_BYTES
    {
        return Err(Error::BundleTooLarge);
    }
    Ok(data)
}
