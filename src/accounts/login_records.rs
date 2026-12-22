use super::{Error, Result, Store, account_id, crypto};
use crate::{
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use data_encoding::BASE32_NOPAD;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const FIELDS: [&str; 3] = ["login_username", "login_password", "login_totp_secret"];

fn invalid_totp() -> Error {
    Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "INVALID_ACCOUNT_TOTP",
        "Enter a valid Base32 secret or TOTP otpauth URI (SHA1/SHA256/SHA512, 6/8 digits, period 1-300 seconds)",
    )
}

fn base32(value: &str) -> Result<String> {
    let cleaned: String = value
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    let normalized = cleaned.trim_end_matches('=').to_ascii_uppercase();
    if normalized.is_empty() || BASE32_NOPAD.decode(normalized.as_bytes()).is_err() {
        return Err(invalid_totp());
    }
    Ok(normalized)
}

fn normalize_totp(value: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(String::new());
    }
    if !value.contains("://") {
        return base32(value);
    }
    // The URL and form parsers tolerate malformed escapes. The original editor rejects them.
    let bytes = value.as_bytes();
    if bytes.iter().enumerate().any(|(i, b)| {
        *b == b'%'
            && !bytes
                .get(i + 1..i + 3)
                .is_some_and(|v| v.iter().all(u8::is_ascii_hexdigit))
    }) {
        return Err(invalid_totp());
    }
    let mut uri = reqwest::Url::parse(value).map_err(|_| invalid_totp())?;
    let authority = value
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""));
    if uri.scheme() != "otpauth"
        || authority != Some("totp")
        || uri.query().is_some_and(|q| q.contains(';'))
    {
        return Err(invalid_totp());
    }
    let mut pairs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (key, value) in uri.query_pairs() {
        let values = pairs.entry(key.to_string()).or_default();
        if matches!(key.as_ref(), "secret" | "digits" | "algorithm" | "period")
            && !values.is_empty()
        {
            return Err(invalid_totp());
        }
        match key.as_ref() {
            "algorithm" if !matches!(value.as_ref(), "" | "SHA1" | "SHA256" | "SHA512") => {
                return Err(invalid_totp());
            }
            "digits" if !matches!(value.as_ref(), "" | "6" | "8") => return Err(invalid_totp()),
            "period"
                if !value.is_empty()
                    && !value.parse::<u16>().is_ok_and(|n| (1..=300).contains(&n)) =>
            {
                return Err(invalid_totp());
            }
            "secret" => values.push(base32(&value)?),
            _ => values.push(value.into_owned()),
        }
    }
    if !pairs.contains_key("secret") {
        return Err(invalid_totp());
    }
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (key, values) in pairs {
        for value in values {
            query.append_pair(&key, &value);
        }
    }
    uri.set_query(Some(
        &query.finish().replace("%7E", "~").replace('*', "%2A"),
    ));
    Ok(uri.into())
}

pub(super) fn normalize(incoming: &mut Map<String, Value>) -> Result<bool> {
    let mut changed = false;
    for key in FIELDS {
        if let Some(raw) = incoming.get_mut(key) {
            let value = raw
                .as_str()
                .filter(|s| s.len() <= 4096)
                .ok_or(Error::ProxyFailure(
                    StatusCode::BAD_REQUEST,
                    "INVALID_ACCOUNT_LOGIN",
                    "Login credentials must be strings of at most 4096 bytes",
                ))?;
            if key == "login_totp_secret" {
                let normalized = normalize_totp(value)?;
                if normalized != value {
                    *raw = normalized.into();
                    changed = true;
                }
            }
        }
    }
    Ok(changed)
}

pub(super) fn take(incoming: &mut Map<String, Value>) -> Result<Map<String, Value>> {
    normalize(incoming)?;
    Ok(FIELDS
        .into_iter()
        .filter_map(|key| incoming.remove(key).map(|v| (key.into(), v)))
        .collect())
}

#[derive(sqlx::FromRow)]
struct LoginSource {
    platform: String,
    kind: String,
    parent: Option<String>,
    shadow: bool,
    memberships: String,
    envelope: Vec<u8>,
}

impl LoginSource {
    async fn load(
        db: &mut sqlx::SqliteConnection,
        id: &str,
        policy: Option<&crate::settings::ScopedKeyPolicy>,
    ) -> Result<Self> {
        let row: Self = sqlx::query_as("SELECT a.platform, a.account_type AS kind, a.parent_account_id AS parent,
            coalesce(a.quota_dimension='spark',0) AS shadow,
            (SELECT json_group_array(group_id) FROM upstream_account_groups WHERE account_id=a.id) AS memberships,
            d.envelope FROM upstream_account_data d JOIN managed_upstream_accounts a ON a.id=d.account_id WHERE a.id=? AND a.deleted_at IS NULL")
            .bind(id).fetch_optional(db).await?.ok_or(if policy.is_some() { super::list::scoped::MISSING } else { Error::AccountNotFound })?;
        if let Some(policy) = policy {
            let groups: Vec<String> =
                serde_json::from_str(&row.memberships).map_err(|_| Error::Storage)?;
            if !policy.allows_account("accounts.login.read", &row.platform, &row.kind, &groups) {
                return Err(super::list::scoped::MISSING);
            }
        }
        Ok(row)
    }
}

pub(super) fn login_fields(credentials: &super::dto::Object) -> Value {
    let mut data = Map::new();
    for key in FIELDS {
        let text = match credentials.get(key) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        data.insert(key.into(), text.into());
    }
    data.into()
}

pub(super) async fn read(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> Response {
    let result: Result<Value> = async {
        let mut tx = store.0.begin().await?;
        let (_, policy) = actor
            .policy_on(&mut tx, ScopedPermission::AccountLoginRead)
            .await
            .map_err(Error::Authorization)?;
        let id = account_id(&raw)?;
        let source = LoginSource::load(&mut tx, &id, policy.as_ref()).await?;
        if policy.is_some() && (source.shadow || source.parent.is_some()) {
            let parent = source
                .parent
                .as_deref()
                .filter(|p| *p != id)
                .ok_or(super::list::scoped::MISSING)?;
            let owner = LoginSource::load(&mut tx, parent, policy.as_ref()).await?;
            if owner.shadow || owner.parent.is_some() {
                return Err(super::list::scoped::MISSING);
            }
        }
        let private = crypto::open(&store.1, &id, &source.envelope)?;
        tx.commit().await?;
        Ok(login_fields(&private.credentials))
    }
    .await;
    let mut response = result.map(proxies::success).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}
