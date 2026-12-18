use super::{
    Error, Result, crypto,
    dto::{ListQuery, Outcome, Proxy},
};
use crate::{
    Store,
    auth::{Subject, keys::Keys},
};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

pub(crate) async fn admin(db: &mut SqliteConnection, who: &Subject) -> Result<()> {
    if let Some(tag) = &who.global_key {
        return match Store::global_admin_owner(db, tag).await {
            Ok(id) if id == who.id => Ok(()),
            Err(crate::auth::Error::Unavailable) => Err(Error::Storage),
            _ => Err(Error::Denied),
        };
    }
    let ok:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM auth_sessions s JOIN users u ON u.id=s.user_id AND u.token_version=s.token_version AND u.totp_enabled=s.mfa_verified WHERE s.sid=? AND u.id=? AND s.refresh_expires>unixepoch() AND u.deleted_at IS NULL AND u.status='active' AND u.role='admin')").bind(&who.sid).bind(&who.id).fetch_one(db).await?;
    if ok { Ok(()) } else { Err(Error::Denied) }
}

pub(crate) async fn authorize_write(db: &mut SqliteConnection, who: &Subject) -> Result<()> {
    admin(db, who).await?;
    require_acknowledgement(db, &who.id).await
}

pub(crate) async fn require_acknowledgement(db: &mut SqliteConnection, owner: &str) -> Result<()> {
    if !crate::admin_compliance::accepted_on(db, owner).await? {
        return Err(Error::ProxyFailure(
            axum::http::StatusCode::LOCKED,
            "ADMIN_COMPLIANCE_ACK_REQUIRED",
            "administrator compliance acknowledgement is required",
        ));
    }
    Ok(())
}

pub(super) async fn import(
    store: &Store,
    actor: &crate::auth::scoped::AdminCredential,
    items: Vec<Proxy>,
) -> axum::response::Result<Outcome> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let owner = actor
        .actor_on(&mut tx, crate::auth::scoped::ScopedPermission::FullAccess)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &owner)
        .await
        .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    let mut probes = super::ImportProbes::for_proxy_file();
    let (result, _) = import_rows(&mut tx, &store.1, items, &mut probes, false).await?;
    probes.commit(tx, store, |_| {}).await?;
    Ok(result)
}

pub(crate) async fn resolve_ref(
    db: &mut SqliteConnection,
    keys: &Keys,
    raw: &str,
    failed: &std::collections::HashSet<Vec<u8>>,
) -> Result<Option<String>> {
    let tag = crypto::reference(keys, raw);
    if failed.contains(&tag) {
        return Ok(None);
    }
    Ok(sqlx::query_scalar(
        "SELECT min(proxy_id) FROM current_upstream_proxy_refs WHERE tag=? HAVING count(*)=1",
    )
    .bind(tag)
    .fetch_optional(db)
    .await?)
}

// Source-bound imports are atomic. Resolve unambiguous in-file dependencies before
// consulting target names, while retaining the original row index for diagnostics.
fn bound_order(items: &[Proxy]) -> Result<Vec<usize>> {
    let mut positions = std::collections::HashMap::new();
    for (i, row) in items.iter().enumerate() {
        let name = if row.name.trim().is_empty() {
            "imported-proxy"
        } else {
            row.name.as_str()
        };
        positions
            .entry(name)
            .and_modify(|index| *index = None)
            .or_insert(Some(i));
    }
    let mut dependencies = Vec::with_capacity(items.len());
    for row in items {
        if let Some(backup) = &row.source_backup {
            dependencies.push(backup.dependency);
            continue;
        }
        let position = match positions.get(row.backup_proxy_name.as_str()) {
            Some(None) => return Err(super::MIGRATION_PROXY_CONFLICT),
            Some(&index) => index,
            None => None,
        };
        dependencies.push(position);
    }
    Ok(super::export::dependency_order(&dependencies))
}

pub(crate) async fn import_rows(
    db: &mut SqliteConnection,
    keys: &Keys,
    mut items: Vec<Proxy>,
    probes: &mut super::ImportProbes,
    bound: bool,
) -> Result<(Outcome, std::collections::HashSet<Vec<u8>>)> {
    let mut result = Outcome::default();
    let mut failed = std::collections::HashSet::new();
    let order = if bound {
        bound_order(&items)?
    } else {
        (0..items.len()).collect()
    };
    for index in order {
        let row = &mut items[index];
        let before = result.proxy_failed;
        if let Err(msg) = row.check() {
            result.proxy_failed += 1;
            result.note(index, msg);
        } else {
            if row.name.trim().is_empty() {
                row.name = "imported-proxy".into();
            }
            apply(db, keys, index, row, &mut result, probes, bound).await?;
        }
        if bound && !result.errors.is_empty() {
            return Err(super::MIGRATION_PROXY_CONFLICT);
        }
        if result.proxy_failed > before {
            failed.extend(crypto::tags(keys, row).1);
        }
    }
    if bound {
        // A cycle can reference a pre-existing name that a later row makes ambiguous.
        let names: std::collections::HashSet<_> = items
            .iter()
            .map(|row| row.backup_proxy_name.as_str())
            .filter(|name| !name.is_empty())
            .collect();
        if !names.is_empty() {
            let ambiguous: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM current_upstream_proxies
                 WHERE name IN (SELECT value FROM json_each(?)) GROUP BY name HAVING count(*)>1)",
            )
            .bind(serde_json::to_string(&names).map_err(|_| Error::Storage)?)
            .fetch_one(db)
            .await?;
            if ambiguous {
                return Err(super::MIGRATION_PROXY_CONFLICT);
            }
        }
    }
    Ok((result, failed))
}

async fn apply(
    db: &mut SqliteConnection,
    keys: &Keys,
    index: usize,
    row: &Proxy,
    out: &mut Outcome,
    probes: &mut super::ImportProbes,
    bound: bool,
) -> Result<()> {
    let (tag, refs) = crypto::tags(keys, row);
    let mut matches: Vec<(String, String)> = sqlx::query_as(
        "SELECT id,status FROM current_upstream_proxies WHERE identity_tag=? LIMIT 2",
    )
    .bind(&tag)
    .fetch_all(&mut *db)
    .await?;
    if matches.len() > 1 {
        out.proxy_failed += 1;
        out.note(index, "proxy identity matches multiple endpoints");
        return Ok(());
    }
    let existing = matches.pop();
    // Reject a conflicting alias even when one owner is the correct endpoint.
    for reference in &refs {
        let conflict: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM current_upstream_proxy_refs WHERE tag=? AND proxy_id IS NOT ?)",
        )
        .bind(reference)
        .bind(existing.as_ref().map(|(id, _)| id))
        .fetch_one(&mut *db)
        .await?;
        if conflict {
            out.proxy_failed += 1;
            out.note(index, "proxy reference conflicts with another endpoint");
            return Ok(());
        }
    }
    let status = row.status().map_err(Error::Bad)?;
    let id = existing
        .as_ref()
        .map_or_else(|| uuid::Uuid::now_v7().to_string(), |(id, _)| id.clone());
    let reuse = existing.is_some();
    if reuse {
        out.proxy_reused += 1;
        // The proxy file retests a known UUID even if its optional status update fails.
        probes.reused(&id);
    }
    if bound && reuse {
        verify_migration_proxy(db, keys, row, &id).await?;
    } else if existing
        .as_ref()
        .is_none_or(|(_, old)| status.is_some_and(|s| s != old))
    {
        let backup: Option<String> = if let Some(source) = &row.source_backup {
            Some(
                source
                    .route
                    .resolve(db, keys)
                    .await?
                    .ok_or(super::MIGRATION_PROXY_CONFLICT)?,
            )
        } else if row.backup_proxy_name.is_empty() {
            None
        } else {
            // A duplicate name is ambiguous; do not silently route to the wrong endpoint.
            let ids: Vec<String> = sqlx::query_scalar(
                "SELECT id FROM current_upstream_proxies WHERE name=? ORDER BY id LIMIT 2",
            )
            .bind(&row.backup_proxy_name)
            .fetch_all(&mut *db)
            .await?;
            if ids.len() > 1 {
                if !reuse {
                    out.proxy_failed += 1;
                }
                out.note(index, "backup proxy name is ambiguous");
                return Ok(());
            }
            ids.into_iter().next()
        };
        let mode = if row.fallback_mode.is_empty() {
            "none"
        } else {
            &row.fallback_mode
        };
        let mode = if !reuse && backup.is_none() && !row.backup_proxy_name.is_empty() {
            out.note(
                index,
                "backup proxy not found, fallback_mode downgraded to none",
            );
            "none"
        } else {
            mode
        };
        let issue = if mode == "proxy" && backup.is_none() {
            Some("backup proxy required when fallback_mode=proxy")
        } else if backup.as_ref() == Some(&id) {
            Some("proxy cannot be its own backup")
        } else if (!reuse && !row.fits_storage()) || mode.len() > 20 || mode.contains('\0') {
            Some("invalid proxy storage fields")
        } else if row.expiry_warn_days < 0 {
            Some("expiry_warn_days must be >= 0")
        } else if i32::try_from(row.expiry_warn_days).is_err() {
            Some("expiry_warn_days exceeds storage range")
        } else if row
            .expires_at
            .is_some_and(|v| !(-62167219200..=253402300799).contains(&v))
        {
            Some("invalid proxy expiry")
        } else {
            None
        };
        if let Some(msg) = issue {
            if !reuse {
                out.proxy_failed += 1;
            }
            out.note(index, msg);
            return Ok(());
        }
        if reuse {
            sqlx::query("UPDATE upstream_proxies SET status=?,expires_at=?,fallback_mode=?,backup_proxy_id=?,expiry_warn_days=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?").bind(status).bind(row.expires_at).bind(mode).bind(backup).bind(row.expiry_warn_days).bind(&id).execute(&mut *db).await?;
            crate::accounts::invalidate_proxy_probes(db, keys, &id).await?;
        } else {
            sqlx::query("INSERT INTO upstream_proxies(id,identity_tag,name,protocol,host,port,auth_sealed,auth_match_tag,status,expires_at,fallback_mode,backup_proxy_id,expiry_warn_days) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)").bind(&id).bind(tag).bind(&row.name).bind(&row.protocol).bind(&row.host).bind(row.port).bind(crypto::seal(keys,&id,row)?).bind(crypto::auth_match(keys,&row.username,&row.password)).bind(status.unwrap_or("active")).bind(row.expires_at).bind(mode).bind(backup).bind(row.expiry_warn_days).execute(&mut *db).await?;
            out.proxy_created += 1;
            probes.created(&id, crypto::probe_endpoint(keys, row));
        }
    }
    for reference in refs {
        sqlx::query(
            "INSERT INTO upstream_proxy_refs(tag,proxy_id) VALUES(?,?) ON CONFLICT(tag,proxy_id) DO NOTHING",
        )
        .bind(reference)
        .bind(&id)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

// The pinned per-account export can omit the backup name when it is outside
// the selection. Preserve a live, already configured backup in that case.
async fn verify_migration_proxy(
    db: &mut SqliteConnection,
    keys: &Keys,
    source: &Proxy,
    id: &str,
) -> Result<()> {
    let (stored, backup, _) = load(db, id).await?.into_edit_fields(keys)?;
    let mode = if source.fallback_mode.is_empty() {
        "none"
    } else {
        &source.fallback_mode
    };
    if source.name != stored.name
        || crypto::probe_endpoint(keys, source) != crypto::probe_endpoint(keys, &stored)
        || source
            .status()
            .map_err(Error::Bad)?
            .is_some_and(|s| Some(s) != stored.status().ok().flatten())
        || source.expires_at != stored.expires_at
        || mode != stored.fallback_mode
        || source.expiry_warn_days != stored.expiry_warn_days
    {
        return Err(super::MIGRATION_PROXY_CONFLICT);
    }
    if !source.backup_proxy_name.is_empty() {
        let resolved: Option<String> = sqlx::query_scalar(
            "SELECT min(id) FROM current_upstream_proxies WHERE name=? HAVING count(*)=1",
        )
        .bind(&source.backup_proxy_name)
        .fetch_optional(&mut *db)
        .await?;
        if resolved.is_none() || resolved != backup {
            return Err(super::MIGRATION_PROXY_CONFLICT);
        }
    }
    if mode == "proxy" {
        let live: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM current_upstream_proxies WHERE id=? AND id<>?)",
        )
        .bind(backup)
        .bind(id)
        .fetch_one(db)
        .await?;
        if !live {
            return Err(super::MIGRATION_PROXY_CONFLICT);
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
pub(super) struct ProxyRow {
    id: String,
    name: String,
    protocol: String,
    host: String,
    port: i64,
    auth_sealed: Vec<u8>,
    status: String,
    expires: Option<String>,
    expires_at: Option<i64>,
    fallback_mode: String,
    backup_proxy_id: Option<String>,
    expiry_warn_days: i64,
    created_at: String,
    updated_at: String,
    account_count: Option<i64>,
    #[sqlx(default)]
    observation: Option<String>,
}
impl ProxyRow {
    pub(super) fn into_edit_fields(self, keys: &Keys) -> Result<(Proxy, Option<String>, Vec<u8>)> {
        let (username, password) = crypto::open(keys, &self.id, &self.auth_sealed)?;
        let fields = Proxy {
            name: self.name,
            protocol: self.protocol,
            host: self.host,
            port: self.port,
            username,
            password,
            status: self.status,
            expires_at: self.expires_at,
            fallback_mode: self.fallback_mode,
            expiry_warn_days: self.expiry_warn_days,
            ..Default::default()
        };
        Ok((fields, self.backup_proxy_id, self.auth_sealed))
    }

    pub(super) fn view(self, keys: &Keys) -> Result<Value> {
        let (user, pass) = crypto::open(keys, &self.id, &self.auth_sealed)?;
        let mut v = json!({"id":self.id,"name":self.name,"protocol":self.protocol,"host":self.host,"port":self.port,"username":user,"status":self.status,"expires_at":self.expires,"fallback_mode":self.fallback_mode,"backup_proxy_id":self.backup_proxy_id,"expiry_warn_days":self.expiry_warn_days,"created_at":self.created_at,"updated_at":self.updated_at});
        if let Some(n) = self.account_count {
            v["account_count"] = n.into();
        }
        if let Some(obs) = self.observation {
            let fields: serde_json::Map<String, Value> =
                serde_json::from_str(&obs).map_err(|_| Error::Storage)?;
            // Go exposes only the list DTO's observation fields. Other cache metadata stays private.
            for key in [
                "latency_ms",
                "latency_status",
                "latency_message",
                "ip_address",
                "country",
                "country_code",
                "region",
                "city",
                "quality_status",
                "quality_score",
                "quality_grade",
                "quality_summary",
                "quality_checked",
            ] {
                if let Some(value) = fields.get(key) {
                    v[key] = value.clone();
                }
            }
        }
        if !pass.is_empty() {
            v["password"] = pass.into();
        }
        Ok(v)
    }
}
const OBSERVATION: &str = "(SELECT observation FROM proxy_latency WHERE proxy_id=p.id)";
const DIRECT_COUNT: &str =
    "(SELECT count(*) FROM upstream_accounts a WHERE a.proxy_id=p.id AND a.deleted_at IS NULL)";
const COLUMNS: &str = "p.*,strftime('%Y-%m-%dT%H:%M:%SZ',p.expires_at,'unixepoch') expires";
const PROXY_NOT_FOUND: Error = Error::ProxyFailure(
    axum::http::StatusCode::NOT_FOUND,
    "PROXY_NOT_FOUND",
    "proxy not found",
);

pub(super) async fn load(db: &mut SqliteConnection, id: &str) -> Result<ProxyRow> {
    sqlx::query_as(&format!(
        "SELECT {COLUMNS},NULL account_count FROM current_upstream_proxies p WHERE p.id=?"
    ))
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(PROXY_NOT_FOUND)
}

pub(super) async fn stats(store: &Store, who: &Subject, id: &str) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    admin(&mut tx, who).await?;
    let (total, known, active): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(a.id), count(d.status), count(*) FILTER (WHERE d.status='active')
         FROM current_upstream_proxies p
         LEFT JOIN upstream_accounts a ON a.proxy_id=p.id AND a.deleted_at IS NULL
         LEFT JOIN upstream_account_data d ON d.account_id=a.id
         WHERE p.id=? GROUP BY p.id",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(PROXY_NOT_FOUND)?;
    if known != total {
        return Err(Error::Storage);
    }
    tx.commit().await?;
    Ok(json!({
        "total_accounts": total,
        "active_accounts": active,
        "total_requests": null,
        "success_rate": null,
        "average_latency": null,
    }))
}

pub(super) async fn active_choices(
    store: &Store,
    db: &mut SqliteConnection,
    counted: bool,
) -> Result<Value> {
    let (count, observation, order) = if counted {
        (
            DIRECT_COUNT,
            OBSERVATION,
            " ORDER BY p.created_at DESC,p.id",
        )
    } else {
        ("NULL", "NULL", "")
    };
    let sql = format!(
        "SELECT {COLUMNS},{count} account_count,{observation} observation FROM current_upstream_proxies p WHERE p.status='active'{order}"
    );
    let rows = sqlx::query_as::<_, ProxyRow>(&sql).fetch_all(db).await?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|r| r.view(&store.1))
            .collect::<Result<_>>()?,
    ))
}
pub(super) async fn list(store: &Store, db: &mut SqliteConnection, q: ListQuery) -> Result<Value> {
    let number = |s: &str| s.parse::<i64>().ok().filter(|&v| v > 0);
    let size = number(if q.page_size.is_empty() {
        &q.limit
    } else {
        &q.page_size
    })
    .filter(|&v| v <= 1000)
    .unwrap_or(20);
    let page = number(&q.page).unwrap_or(1).min(i64::MAX / size);
    let total: i64 = q
        .filtered("SELECT count(*)")
        .build_query_scalar()
        .fetch_one(&mut *db)
        .await?;
    let mut query = q.filtered(&format!(
        "SELECT {COLUMNS},{DIRECT_COUNT} account_count,{OBSERVATION} observation"
    ));
    q.order(&mut query);
    let rows: Vec<ProxyRow> = query
        .push(" LIMIT ")
        .push_bind(size)
        .push(" OFFSET ")
        .push_bind((page - 1) * size)
        .build_query_as()
        .fetch_all(db)
        .await?;
    let items = rows
        .into_iter()
        .map(|r| r.view(&store.1))
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":((total+size-1)/size).max(1)}),
    )
}

impl ListQuery {
    pub(super) fn filtered(&self, select: &str) -> QueryBuilder<'_, Sqlite> {
        let mut sql = QueryBuilder::new(select.to_owned());
        sql.push(" FROM current_upstream_proxies p WHERE 1=1");
        if !self.protocol.is_empty() {
            sql.push(" AND p.protocol=").push_bind(&self.protocol);
        }
        if !self.status.is_empty() {
            sql.push(" AND p.status=").push_bind(&self.status);
        }
        let search: String = self.search.trim().chars().take(100).collect();
        if !search.is_empty() {
            sql.push(" AND p.name REGEXP ")
                .push_bind(format!("(?i){}", regex::escape(&search)));
        }
        sql
    }

    pub(super) fn order(&self, sql: &mut QueryBuilder<'_, Sqlite>) {
        let field = match self.sort_by.trim().to_ascii_lowercase().as_str() {
            "name" => "p.name",
            "status" => "p.status",
            "protocol" => "p.protocol",
            "created_at" => "p.created_at",
            "expiry" => "p.expires_at",
            "account_count" => DIRECT_COUNT,
            _ => "p.id",
        };
        let (order, nulls) = if self.sort_order.trim().eq_ignore_ascii_case("asc") {
            ("ASC", "NULLS LAST")
        } else {
            ("DESC", "NULLS FIRST")
        };
        let tie = if field == DIRECT_COUNT { "DESC" } else { order };
        sql.push(format!(" ORDER BY {field} {order} {nulls},p.id {tie}"));
    }
}
