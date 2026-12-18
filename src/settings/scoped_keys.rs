use super::{Admin, Error, Store, ok};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
pub(super) mod write;

fn generate_key(id: &str) -> Result<(String, String), crate::auth::Error> {
    let mut random = zeroize::Zeroizing::new([0u8; 32]);
    getrandom::fill(random.as_mut()).map_err(|_| crate::auth::Error::Unavailable)?;
    let key = format!("adm_sc_{id}_{}", hex::encode(random.as_slice()));
    let hash = hex::encode(Sha256::digest(key.as_bytes()));
    Ok((key, hash))
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Rule {
    permissions: Option<Vec<String>>,
    group_ids: Option<Vec<String>>,
    all_groups: bool,
    include_ungrouped: bool,
    account_types: Option<Vec<String>>,
    platforms: Option<Vec<String>>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Policy {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) full_access: bool,
    rules: Option<Vec<Rule>>,
    pub(crate) global_permissions: Option<Vec<String>>,
}

impl Policy {
    pub(crate) fn allows_account(
        &self,
        permission: &str,
        platform: &str,
        kind: &str,
        groups: &[String],
    ) -> bool {
        self.account_rules(platform, kind, groups)
            .any(|rule| rule.permissions.iter().flatten().any(|p| p == permission))
    }

    pub(crate) fn account_in_scope(&self, platform: &str, kind: &str, groups: &[String]) -> bool {
        self.account_rules(platform, kind, groups).any(|rule| {
            rule.permissions
                .iter()
                .flatten()
                .any(|p| p.starts_with("accounts."))
        })
    }

    fn account_rules<'a>(
        &'a self,
        platform: &'a str,
        kind: &'a str,
        groups: &'a [String],
    ) -> impl Iterator<Item = &'a Rule> {
        self.rules.iter().flatten().filter(move |rule| {
            rule.account_types.iter().flatten().any(|t| t == kind)
                && rule
                    .platforms
                    .as_ref()
                    .is_none_or(|ps| ps.is_empty() || ps.iter().any(|p| p == platform))
                && if groups.is_empty() {
                    rule.include_ungrouped
                } else {
                    rule.all_groups
                        || rule
                            .group_ids
                            .iter()
                            .flatten()
                            .any(|id| !id.is_empty() && groups.contains(id))
                }
        })
    }

    pub(crate) fn allows_account_group(
        &self,
        permission: &str,
        platform: &str,
        kind: &str,
        groups: &[String],
        target: &str,
    ) -> bool {
        !target.is_empty()
            && self
                .account_rules(platform, kind, groups)
                .filter(|rule| rule.permissions.iter().flatten().any(|p| p == permission))
                .any(|rule| {
                    rule.all_groups || rule.group_ids.iter().flatten().any(|id| id == target)
                })
    }
    pub(crate) fn reads_all_groups(&self) -> bool {
        self.full_access
            || self
                .global_permissions
                .as_ref()
                .is_some_and(|ps| ps.iter().any(|p| p == "groups.read"))
    }
    pub(crate) fn allows_model_candidates(&self, group: Option<(&str, &str)>) -> bool {
        self.reads_all_groups() || self.group_rule("groups.models.read", group)
    }
    pub(crate) fn reads_group_detail(&self) -> bool {
        self.allows_model_candidates(None) || self.group_rule("groups.list.read", None)
    }
    pub(crate) fn group_rule(&self, permission: &str, group: Option<(&str, &str)>) -> bool {
        self.rules.iter().flatten().any(|rule| {
            rule.permissions.iter().flatten().any(|p| p == permission)
                && group.is_none_or(|(id, platform)| {
                    (rule.all_groups || rule.group_ids.iter().flatten().any(|g| g == id))
                        && rule
                            .platforms
                            .as_ref()
                            .is_none_or(|ps| ps.is_empty() || ps.iter().any(|p| p == platform))
                })
        })
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    name: String,
    description: String,
    key_prefix: String,
    enabled: bool,
    expires_us: Option<i64>,
    allowed_ips: String,
    policy: String,
    created_by: String,
    created_us: i64,
    updated_us: i64,
    last_used_us: Option<i64>,
    last_used_ip: String,
    revoked_us: Option<i64>,
}
fn timestamp(us: i64) -> Result<String, Error> {
    let stamp = chrono::DateTime::from_timestamp_micros(us)
        .ok_or(Error::Unavailable)?
        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
    if let Some((sec, frac)) = stamp.trim_end_matches('Z').split_once('.') {
        return Ok(format!("{sec}.{}Z", frac.trim_end_matches('0')));
    }
    Ok(stamp)
}
impl Row {
    fn response(self) -> Result<Value, Error> {
        let ips: Option<Vec<String>> =
            serde_json::from_str(&self.allowed_ips).map_err(|_| Error::Unavailable)?;
        let policy: Option<Policy> =
            serde_json::from_str(&self.policy).map_err(|_| Error::Unavailable)?;
        Ok(
            json!({"id":self.id,"name":self.name,"description":self.description,"key_prefix":self.key_prefix,"enabled":self.enabled,
            "expires_at":self.expires_us.map(timestamp).transpose()?,"allowed_ips":ips,"policy":policy.unwrap_or_default(),"created_by":self.created_by,
            "created_at":timestamp(self.created_us)?,"updated_at":timestamp(self.updated_us)?,"last_used_at":self.last_used_us.map(timestamp).transpose()?,
            "last_used_ip":self.last_used_ip,"revoked_at":self.revoked_us.map(timestamp).transpose()?}),
        )
    }
}
async fn items(db: &mut SqliteConnection) -> Result<Vec<Value>, Error> {
    let rows:Vec<Row>=sqlx::query_as("SELECT id,name,description,key_prefix,enabled,expires_us,allowed_ips,policy,created_by,created_us,updated_us,last_used_us,last_used_ip,revoked_us FROM scoped_admin_api_keys WHERE deleted_us IS NULL ORDER BY created_us DESC,id").fetch_all(db).await?;
    rows.into_iter().map(Row::response).collect()
}
pub(super) async fn list(_: Admin, State(store): State<Store>) -> Result<Json<Value>, Error> {
    let items = items(&mut *store.0.acquire().await?).await?;
    // Catalog from the fixed upstream backend/internal/pkg/adminaccess/catalog.go (MIT).
    let permissions: Value = serde_json::from_str(include_str!("scoped-key-permissions.json"))
        .map_err(|_| Error::Unavailable)?;
    Ok(ok(json!({"items":items,"permissions":permissions})))
}

enum Change {
    Revoke,
    Remove,
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({"code":404,"reason":"ADMIN_KEY_NOT_FOUND","message":"Admin key not found"})),
    )
        .into_response()
}

pub(super) async fn check_write(
    db: &mut SqliteConnection,
    claims: &crate::auth::AdminProof,
) -> Result<crate::auth::Subject, Response> {
    let actor = Store::admin_on(db, claims)
        .await
        .map_err(IntoResponse::into_response)?;
    let accepted = crate::admin_compliance::accepted_on(db, &actor.id)
        .await
        .map_err(crate::auth::Error::from)
        .map_err(IntoResponse::into_response)?;
    if !accepted {
        return Err(crate::admin_compliance::locked());
    }
    crate::proxies::require_admin_step_up(db, &actor)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(actor)
}

impl Store {
    async fn change_scoped_key(
        &self,
        claims: &crate::auth::AdminProof,
        id: &str,
        change: Change,
    ) -> Result<Response, crate::auth::Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        if let Err(response) = check_write(&mut tx, claims).await {
            return Ok(response);
        }
        let (query, message) = match change {
            Change::Revoke => (
                "UPDATE scoped_admin_api_keys SET revoked_us=?1,updated_us=?1,enabled=0 WHERE id=?2 AND revoked_us IS NULL",
                "管理密钥已永久撤销",
            ),
            Change::Remove => (
                "UPDATE scoped_admin_api_keys SET deleted_us=?1,updated_us=?1 WHERE id=?2 AND revoked_us IS NOT NULL AND deleted_us IS NULL",
                "密钥已从列表移除，历史操作记录仍会继续保留",
            ),
        };
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let changed = sqlx::query(query)
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if changed == 0 {
            return Ok(not_found());
        }
        tx.commit().await?;
        Ok(ok(json!({"message":message})).into_response())
    }
}

impl Store {
    async fn rotate_scoped_key(
        &self,
        claims: &crate::auth::AdminProof,
        id: &str,
    ) -> Result<Response, crate::auth::Error> {
        let expected:Option<String>=sqlx::query_scalar("SELECT key_hash FROM scoped_admin_api_keys WHERE id=? AND revoked_us IS NULL AND deleted_us IS NULL")
            .bind(id).fetch_optional(&self.0).await?;
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        if let Err(response) = check_write(&mut tx, claims).await {
            return Ok(response);
        }
        let Some(expected) = expected else {
            return Ok(not_found());
        };
        let (key, hash) = generate_key(id)?;
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let row=sqlx::query_as::<_,Row>("UPDATE scoped_admin_api_keys SET key_hash=?,updated_us=? WHERE id=? AND key_hash=? AND revoked_us IS NULL AND deleted_us IS NULL RETURNING id,name,description,key_prefix,enabled,expires_us,allowed_ips,policy,created_by,created_us,updated_us,last_used_us,last_used_ip,revoked_us")
            .bind(hash).bind(now).bind(id).bind(expected).fetch_optional(&mut *tx).await?;
        let Some(row) = row else {
            return Ok((StatusCode::CONFLICT,Json(json!({"code":409,"reason":"ADMIN_KEY_CONFLICT","message":"密钥已变化，请刷新后重试"}))).into_response());
        };
        let item = row
            .response()
            .map_err(|_| crate::auth::Error::Unavailable)?;
        tx.commit().await?;
        let change = crate::audit::key_lifecycle::KeyChange {
            id: id.to_owned(),
            full_access: item["policy"]["full_access"].as_bool().unwrap_or(false),
            previous: None,
        };
        let mut response = ok(json!({"key":key,"item":item})).into_response();
        response.extensions_mut().insert(change);
        Ok(response)
    }
}

pub(super) async fn rotate(
    State(store): State<Store>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, crate::auth::Error> {
    store
        .rotate_scoped_key(&store.admin_claims(&headers)?, &id)
        .await
}

pub(super) async fn revoke(
    State(store): State<Store>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, crate::auth::Error> {
    store
        .change_scoped_key(&store.admin_claims(&headers)?, &id, Change::Revoke)
        .await
}
pub(super) async fn remove(
    State(store): State<Store>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, crate::auth::Error> {
    store
        .change_scoped_key(&store.admin_claims(&headers)?, &id, Change::Remove)
        .await
}

pub(super) async fn admin_access(
    db: &mut SqliteConnection,
    actor: &crate::auth::scoped::AdminCredential,
    write: bool,
    step_up: bool,
) -> Result<(), axum::response::Response> {
    use crate::auth::scoped::{AdminCredential, ScopedPermission};
    use axum::response::IntoResponse;
    if step_up && let AdminCredential::Unrestricted(claims) = actor {
        return check_write(db, claims).await.map(|_| ());
    }
    let id = actor
        .actor_on(db, ScopedPermission::FullAccess)
        .await
        .map_err(IntoResponse::into_response)?;
    if write
        && !crate::admin_compliance::accepted_on(db, &id)
            .await
            .map_err(|_| crate::proxies::Error::Storage.into_response())?
    {
        return Err(crate::admin_compliance::locked());
    }
    if step_up {
        crate::proxies::guard_machine_step_up(db)
            .await
            .map_err(IntoResponse::into_response)?;
    }
    Ok(())
}
