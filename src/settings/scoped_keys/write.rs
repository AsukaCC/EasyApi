use super::{Policy, Row, check_write, generate_key, not_found};
use crate::{
    Store,
    auth::{AdminProof, Error},
};
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Permission {
    id: String,
    scope: String,
}
static SCOPES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str::<Vec<Permission>>(include_str!("../scoped-key-permissions.json"))
        .expect("embedded scoped key permission catalog")
        .into_iter()
        .map(|p| (p.id, p.scope))
        .collect()
});

impl Policy {
    fn valid(&self) -> bool {
        let globals = self.global_permissions.as_deref().unwrap_or_default();
        let rules = self.rules.as_deref().unwrap_or_default();
        if globals.len() > 128
            || rules.len() > 32
            || !globals
                .iter()
                .all(|id| SCOPES.get(id).is_some_and(|s| s == "global"))
        {
            return false;
        }
        rules.iter().all(|r| {
            let perms = r.permissions.as_deref().unwrap_or_default();
            let groups = r.group_ids.as_deref().unwrap_or_default();
            let types = r.account_types.as_deref().unwrap_or_default();
            let platforms = r.platforms.as_deref().unwrap_or_default();
            perms.len() <= 64
                && groups.len() <= 1000
                && types.len() <= 32
                && platforms.len() <= 64
                && perms.iter().all(|id| {
                    matches!(
                        SCOPES.get(id).map(String::as_str),
                        Some("account" | "group")
                    )
                })
                && groups.iter().all(|id| uuid::Uuid::parse_str(id).is_ok())
                && types.iter().all(|t| {
                    matches!(
                        t.as_str(),
                        "oauth"
                            | "setup-token"
                            | "apikey"
                            | "upstream"
                            | "bedrock"
                            | "service_account"
                    )
                })
                && platforms
                    .iter()
                    .all(|p| !p.is_empty() && p.trim() == p && p.len() <= 64 && p != "*")
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(in crate::settings) struct Input {
    name: Option<String>,
    description: Option<String>,
    enabled: Option<bool>,
    confirm_full_access: Option<bool>,
    expires_at: Option<DateTime<Utc>>,
    allowed_ips: Option<Vec<String>>,
    policy: Option<Policy>,
}
#[derive(sqlx::FromRow)]
struct Previous {
    policy: String,
    expires_us: Option<i64>,
    updated_us: i64,
}
type Body = Result<Json<Input>, JsonRejection>;
type Reply = Result<Response, Error>;

fn invalid(reason: &str, message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"code":400,"reason":reason,"message":message})),
    )
        .into_response()
}

impl Store {
    async fn save_scoped_key(&self, claims: &AdminProof, id: Option<String>, input: Body) -> Reply {
        let previous=match &id {
            Some(id)=>sqlx::query_as::<_,Previous>("SELECT policy,expires_us,updated_us FROM scoped_admin_api_keys WHERE id=? AND revoked_us IS NULL AND deleted_us IS NULL")
                .bind(id).fetch_optional(&self.0).await?,None=>None,
        };
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let actor = match check_write(&mut tx, claims).await {
            Ok(actor) => actor,
            Err(res) => return Ok(res),
        };
        let Ok(Json(input)) = input else {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({"code":400,"message":"请求格式无效"})),
            )
                .into_response());
        };
        if id.is_some() && previous.is_none() {
            return Ok(not_found());
        }
        let policy = input.policy.unwrap_or_default();
        let was_full = previous
            .as_ref()
            .map(|p| serde_json::from_str::<Option<Policy>>(&p.policy))
            .transpose()
            .map_err(|_| Error::Unavailable)?
            .flatten()
            .is_some_and(|p| p.full_access);
        if policy.full_access && !was_full && !input.confirm_full_access.unwrap_or_default() {
            return Ok(invalid(
                "ADMIN_KEY_FULL_ACCESS_CONFIRMATION_REQUIRED",
                "开启全权访问需要显式确认",
            ));
        }
        let name = input.name.as_deref().unwrap_or_default().trim();
        let description = input.description.unwrap_or_default();
        let ips = input.allowed_ips.unwrap_or_default();
        let now = DateTime::<Utc>::from(std::time::SystemTime::now());
        let expired = input.expires_at.is_some_and(|end| end <= now);
        let expiry = input.expires_at.map(|t| t.timestamp_micros());
        if let Some(prev) = &previous
            && expired
            && input.expires_at != prev.expires_us.and_then(DateTime::from_timestamp_micros)
        {
            return Ok(invalid("INVALID_ADMIN_KEY_EXPIRY", "新的有效期必须在未来"));
        }
        if name.is_empty() || name.len() > 100 || description.len() > 1000 || ips.len() > 100 {
            return Ok(invalid(
                "INVALID_ADMIN_KEY_INPUT",
                "名称、备注或 IP 列表无效",
            ));
        }
        if expired && previous.is_none() {
            return Ok(invalid("INVALID_ADMIN_KEY_EXPIRY", "有效期必须在未来"));
        }
        if ips
            .iter()
            .any(|s| s.parse::<std::net::IpAddr>().is_err() && s.parse::<ipnet::IpNet>().is_err())
        {
            return Ok(invalid("INVALID_ADMIN_KEY_IP", "IP 或 CIDR 无效"));
        }
        if !policy.valid() {
            return Ok(invalid("INVALID_ADMIN_KEY_POLICY", "权限策略无效"));
        }
        let ips = serde_json::to_string(&ips).map_err(|_| Error::Unavailable)?;
        let full_access = policy.full_access;
        let policy = serde_json::to_string(&policy).map_err(|_| Error::Unavailable)?;
        let enabled = input.enabled.unwrap_or_default();
        let now = now.timestamp_micros();
        let (id, key) = if let (Some(id), Some(previous)) = (id, previous) {
            let version = previous
                .updated_us
                .checked_add(1)
                .ok_or(Error::Unavailable)?
                .max(now);
            let changed=sqlx::query("UPDATE scoped_admin_api_keys SET name=?,description=?,enabled=?,expires_us=?,allowed_ips=?,policy=?,updated_us=? WHERE id=? AND updated_us=? AND revoked_us IS NULL AND deleted_us IS NULL")
                .bind(name).bind(description).bind(enabled).bind(expiry).bind(ips).bind(policy).bind(version).bind(&id).bind(previous.updated_us).execute(&mut *tx).await?;
            if changed.rows_affected() == 0 {
                return Ok((StatusCode::CONFLICT,Json(json!({"code":409,"reason":"ADMIN_KEY_CONFLICT","message":"密钥已变化，请刷新后重试"}))).into_response());
            }
            (id, None)
        } else {
            let mut random = [0u8; 12];
            getrandom::fill(&mut random).map_err(|_| Error::Unavailable)?;
            let id = hex::encode(random);
            let (key, hash) = generate_key(&id)?;
            sqlx::query("INSERT INTO scoped_admin_api_keys(id,name,description,key_prefix,key_hash,enabled,expires_us,allowed_ips,policy,created_by,created_us,updated_us,last_used_ip) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'')")
                .bind(&id).bind(name).bind(description).bind(format!("adm_sc_{id}")).bind(hash).bind(enabled).bind(expiry).bind(ips).bind(policy).bind(actor.id).bind(now).bind(now).execute(&mut *tx).await?;
            (id, Some(key))
        };
        let row = sqlx::query_as::<_, Row>("SELECT * FROM scoped_admin_api_keys WHERE id=?")
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
        let item = row.response().map_err(|_| Error::Unavailable)?;
        tx.commit().await?;
        let change = crate::audit::key_lifecycle::KeyChange {
            id,
            full_access,
            previous: key.is_none().then_some(was_full),
        };
        let mut response = super::ok(match key {
            Some(key) => json!({"key":key,"item":item}),
            None => item,
        })
        .into_response();
        response.extensions_mut().insert(change);
        Ok(response)
    }
}

pub(in crate::settings) async fn create(
    State(store): State<Store>,
    headers: HeaderMap,
    input: Body,
) -> Reply {
    store
        .save_scoped_key(&store.admin_claims(&headers)?, None, input)
        .await
}
pub(in crate::settings) async fn update(
    State(store): State<Store>,
    Path(id): Path<String>,
    headers: HeaderMap,
    input: Body,
) -> Reply {
    store
        .save_scoped_key(&store.admin_claims(&headers)?, Some(id), input)
        .await
}
