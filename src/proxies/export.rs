use super::dto::ListQuery;
use super::{Error, Result, admin, crypto};
use crate::{
    Store,
    auth::{Subject, keys::Keys},
};
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::{HashMap, HashSet};

pub(crate) async fn guard(db: &mut SqliteConnection, who: &Subject) -> Result<()> {
    admin(db, who).await?;
    if who.global_key.is_some() {
        return guard_machine_step_up(db).await;
    }
    let (enabled,bound,valid):(bool,bool,bool)=sqlx::query_as("SELECT p.step_up_enabled,u.totp_enabled,s.step_up_until>unixepoch() FROM panel_settings p CROSS JOIN auth_sessions s JOIN users u ON u.id=s.user_id WHERE p.singleton=1 AND s.sid=? AND u.id=?").bind(&who.sid).bind(&who.id).fetch_one(db).await?;
    if enabled && !bound {
        return Err(Error::TotpRequired);
    }
    if enabled && !valid {
        return Err(Error::StepUpRequired);
    }
    Ok(())
}

pub(crate) async fn authorize_backup(
    db: &mut SqliteConnection,
    actor: &crate::auth::scoped::AdminCredential,
) -> axum::response::Result<()> {
    use crate::auth::scoped::{AdminCredential, ScopedPermission};
    let owner = match actor {
        AdminCredential::Unrestricted(proof) => {
            let subject = Store::admin_on(db, proof).await?;
            guard(db, &subject).await?;
            subject.id
        }
        AdminCredential::Key(_) => {
            let owner = actor.actor_on(db, ScopedPermission::FullAccess).await?;
            guard_machine_step_up(db).await?;
            owner
        }
    };
    if !crate::admin_compliance::accepted_on(db, &owner)
        .await
        .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    Ok(())
}

pub(crate) async fn guard_machine_step_up(db: &mut SqliteConnection) -> Result<()> {
    let enabled: bool =
        sqlx::query_scalar("SELECT step_up_enabled FROM panel_settings WHERE singleton=1")
            .fetch_one(db)
            .await?;
    if enabled {
        return Err(Error::MachineStepUp);
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct ProxyRef {
    id: String,
    name: String,
    backup_proxy_id: Option<String>,
}

#[derive(sqlx::FromRow)]
struct BackupProxy {
    id: String,
    name: String,
    host: String,
    protocol: String,
    port: i64,
    auth_sealed: Vec<u8>,
    status: String,
    expires_at: Option<i64>,
    fallback_mode: String,
    backup_proxy_id: Option<String>,
    expiry_warn_days: i64,
}

// The legacy importer resolves backup names in one pass. Emit dependencies first,
// but only among rows already in scope. Cycles have no restorable one-pass order.
fn import_order(rows: &[ProxyRef]) -> Vec<usize> {
    let positions: HashMap<_, _> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id.as_str(), i))
        .collect();
    let dependencies = rows
        .iter()
        .map(|row| {
            row.backup_proxy_id
                .as_deref()
                .and_then(|id| positions.get(id).copied())
        })
        .collect::<Vec<_>>();
    dependency_order(&dependencies)
}

pub(super) fn dependency_order(dependencies: &[Option<usize>]) -> Vec<usize> {
    let mut dependents = vec![Vec::new(); dependencies.len()];
    let mut waiting = vec![false; dependencies.len()];
    let mut order = Vec::with_capacity(dependencies.len());
    for (i, &backup) in dependencies.iter().enumerate() {
        if let Some(backup) = backup {
            waiting[i] = true;
            dependents[backup].push(i);
        } else {
            order.push(i);
        }
    }
    let mut cursor = 0;
    while cursor < order.len() {
        for &i in &dependents[order[cursor]] {
            waiting[i] = false;
            order.push(i);
        }
        cursor += 1;
    }
    order.extend((0..dependencies.len()).filter(|&i| waiting[i]));
    order
}

/// Only the explicitly selected proxies can contribute credentials or backup names.
pub(crate) async fn selected(
    db: &mut SqliteConnection,
    keys: &Keys,
    ids: &HashSet<String>,
) -> Result<(HashMap<String, String>, Vec<Value>)> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let ids = serde_json::to_string(ids).map_err(|_| Error::Storage)?;
    let refs: Vec<ProxyRef> = sqlx::query_as("SELECT id,name,backup_proxy_id FROM current_upstream_proxies WHERE id IN (SELECT value FROM json_each(?)) ORDER BY id LIMIT ?")
        .bind(ids).bind(MAX_ROWS as i64 + 1).fetch_all(&mut *db).await?;
    let order = import_order(&refs);
    encode(
        db,
        keys,
        &refs,
        order.into_iter().map(|i| refs[i].id.as_str()).collect(),
    )
    .await
}

const MAX_ROWS: usize = 10_000;
const MAX_BYTES: usize = 8 * 1024 * 1024;

async fn encode(
    db: &mut SqliteConnection,
    keys: &Keys,
    refs: &[ProxyRef],
    ordered_ids: Vec<&str>,
) -> Result<(HashMap<String, String>, Vec<Value>)> {
    if refs.len() > MAX_ROWS {
        return Err(Error::BundleTooLarge);
    }
    let names: HashMap<_, _> = refs.iter().map(|r| (&r.id, &r.name)).collect();
    let ordered_ids = serde_json::to_string(&ordered_ids).map_err(|_| Error::Storage)?;
    let mut rows = sqlx::query_as::<_, BackupProxy>(
        "SELECT p.* FROM json_each(?) s JOIN current_upstream_proxies p ON p.id=s.value ORDER BY s.key",
    )
    .bind(ordered_ids)
    .fetch(db);
    let mut size = 0;
    let mut tags = HashMap::new();
    let mut out = Vec::with_capacity(refs.len());
    while let Some(r) = rows.try_next().await? {
        let (username, password) = crypto::open(keys, &r.id, &r.auth_sealed)?;
        let wire = format!(
            "{}|{}|{}|{}|{}",
            r.protocol.trim(),
            r.host.trim(),
            r.port,
            username.trim(),
            password.trim()
        );
        let mut obj = json!({"name":r.name,"host":r.host,"protocol":r.protocol,"port":r.port,"status":r.status,"proxy_key":wire});
        if !r.fallback_mode.is_empty() {
            obj["fallback_mode"] = json!(r.fallback_mode);
        }
        if let Some(n) = r.backup_proxy_id.as_ref().and_then(|b| names.get(b)) {
            obj["backup_proxy_name"] = json!(n);
        }
        if let Some(n) = r.expires_at {
            obj["expires_at"] = n.into();
        }
        if r.expiry_warn_days != 0 {
            obj["expiry_warn_days"] = r.expiry_warn_days.into();
        }
        if !username.is_empty() {
            obj["username"] = username.into();
        }
        if !password.is_empty() {
            obj["password"] = password.into();
        }
        size += serde_json::to_vec(&obj).map_err(|_| Error::Storage)?.len();
        if size > MAX_BYTES {
            return Err(Error::BundleTooLarge);
        }
        tags.insert(r.id, wire);
        out.push(obj);
    }
    Ok((tags, out))
}

pub(super) async fn read(
    store: &Store,
    db: &mut SqliteConnection,
    pairs: &[(String, String)],
) -> Result<Value> {
    let mut ids = HashSet::new();
    let mut filters = ListQuery::default();
    // Gin's Query reads the first value, but ids can be repeated.
    for (k, v) in pairs.iter().rev() {
        match k.as_str() {
            "ids" => {
                for value in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let id =
                        uuid::Uuid::parse_str(value).map_err(|_| Error::Bad("invalid proxy id"))?;
                    ids.insert(id.to_string());
                }
            }
            "protocol" => filters.protocol = v.clone(),
            "status" => filters.status = v.clone(),
            "search" => filters.search = v.clone(),
            "sort_by" => filters.sort_by = v.clone(),
            "sort_order" => filters.sort_order = v.clone(),
            _ => (),
        }
    }
    let (_, proxies) = if !ids.is_empty() {
        selected(db, &store.1, &ids).await?
    } else {
        let search = filters.search.trim().as_bytes();
        filters.search = std::str::from_utf8(&search[..search.len().min(100)])
            .map_err(|_| Error::Bad("invalid proxy search"))?
            .to_owned();
        let mut query = filters.filtered("SELECT p.id,p.name,p.backup_proxy_id");
        filters.order(&mut query);
        let refs: Vec<ProxyRef> = query
            .push(" LIMIT ")
            .push_bind(MAX_ROWS as i64 + 1)
            .build_query_as()
            .fetch_all(&mut *db)
            .await?;
        let ids = refs.iter().map(|r| r.id.as_str()).collect();
        encode(db, &store.1, &refs, ids).await?
    };
    let stamp: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')")
        .fetch_one(&mut *db)
        .await?;
    let pack = json!({"exported_at":stamp,"accounts":[],"proxies":proxies});
    if serde_json::to_vec(&pack).map_err(|_| Error::Storage)?.len() + br#"{"data":}"#.len()
        > MAX_BYTES
    {
        return Err(Error::BundleTooLarge);
    }
    Ok(pack)
}
