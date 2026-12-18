use super::{Error, Result, restore, success};
use crate::Store;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
    routing::{get, post},
};
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Sqlite, SqliteConnection, Transaction};
use std::collections::HashSet;

const MAX: usize = 20000;
type Body<T> = std::result::Result<Json<T>, JsonRejection>;

#[derive(Deserialize, Default)]
struct Emails {
    emails: Option<Vec<Option<String>>>,
}
#[derive(Deserialize)]
struct Users {
    user_ids: Option<Vec<Option<String>>>,
}

pub(super) fn router() -> Router<Store> {
    Router::new()
        .route(
            "/api/v1/admin/settings/registration-email-blacklist",
            get(read).put(replace),
        )
        .route("/api/v1/admin/users/blacklist-matches", post(find))
        .route("/api/v1/admin/users/batch-disable", post(disable))
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
}

async fn authorized(
    store: &Store,
    h: &HeaderMap,
    write: bool,
) -> Result<Transaction<'static, Sqlite>> {
    let claims = store.admin_claims(h)?;
    let mut tx = if write {
        store.0.begin_with("BEGIN IMMEDIATE").await?
    } else {
        store.0.begin().await?
    };
    let admin = Store::admin_on(&mut tx, &claims).await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &admin.id).await? {
        return Err(Error::Compliance);
    }
    Ok(tx)
}

fn normalized(raw: &str) -> Option<String> {
    let email = restore::normalized(raw);
    let (local, domain) = email.split_once('@')?;
    let domain = domain.trim_end_matches('.');
    let valid_label = |label: &str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    (local.len() <= 64
        && !local.is_empty()
        && !local.chars().any(|c| c.is_control() || c.is_whitespace())
        && domain.contains('.')
        && domain.split('.').all(valid_label)
        && local.len() + 1 + domain.len() <= 254)
        .then(|| format!("{local}@{domain}"))
}

pub(crate) fn inbox(email: &str) -> Option<String> {
    let (local, domain) = email.split_once('@')?;
    let local = match local.split_once('+') {
        Some((prefix, _)) if !prefix.is_empty() => prefix,
        _ => local,
    };
    if local.bytes().all(|b| b == b'.') {
        return None;
    }
    let domain = domain.trim_end_matches('.');
    Some(if matches!(domain, "gmail.com" | "googlemail.com") {
        format!("{}@gmail.com", local.replace('.', ""))
    } else {
        format!("{local}@{domain}")
    })
}

// Keep in sync with the ASCII candidate key in migration 0119.
pub(crate) fn local_probe(email: &str) -> String {
    email
        .split(['+', '@'])
        .next()
        .unwrap_or("")
        .replace('.', "")
}

async fn saved(db: &mut SqliteConnection) -> Result<Vec<String>> {
    Ok(
        sqlx::query_scalar("SELECT email FROM registration_email_blacklist ORDER BY position")
            .fetch_all(db)
            .await?,
    )
}

#[cfg(feature = "legacy-postgres")]
pub fn legacy_blacklist_entries(raw: &str) -> Vec<(String, String)> {
    // The fixed Go reader treats malformed persisted JSON as an empty list.
    let entries: Vec<Option<String>> = serde_json::from_str(raw).unwrap_or_default();
    let mut seen = HashSet::new();
    entries
        .into_iter()
        .flatten()
        .filter_map(|value| normalized(&value))
        .filter(|email| seen.insert(email.clone()))
        .map(|email| {
            let identity = inbox(&email).unwrap_or_else(|| email.clone());
            (email, identity)
        })
        .collect()
}
async fn read(State(store): State<Store>, h: HeaderMap) -> Result<Response> {
    let mut tx = authorized(&store, &h, false).await?;
    Ok(success(json!({"emails":saved(&mut tx).await?,"max":MAX})))
}
async fn replace(State(store): State<Store>, h: HeaderMap, body: Body<Emails>) -> Result<Response> {
    let mut tx = authorized(&store, &h, true).await?;
    let raw = body
        .map_err(|_| Error::BadUpdate)?
        .0
        .emails
        .ok_or(Error::Protected("", "emails is required"))?;
    let mut emails = Vec::new();
    let mut invalid = Vec::new();
    let mut seen = HashSet::new();
    for entry in raw.into_iter().flatten().filter(|v| !v.trim().is_empty()) {
        match normalized(&entry) {
            Some(email) if seen.insert(email.clone()) => emails.push(email),
            Some(_) => (),
            None => invalid.push(entry.trim().to_owned()),
        }
    }
    if !invalid.is_empty() {
        return Err(Error::InvalidBlacklist(invalid));
    }
    if emails.len() > MAX {
        return Err(Error::BlacklistTooLarge);
    }
    let added = save(&mut tx, &emails).await?;
    tx.commit().await?;
    Ok(success(json!({"emails":emails,"added":added,"max":MAX})))
}
async fn save(db: &mut SqliteConnection, emails: &[String]) -> Result<Vec<String>> {
    let old: HashSet<_> = saved(db).await?.into_iter().collect();
    sqlx::query("DELETE FROM registration_email_blacklist")
        .execute(&mut *db)
        .await?;
    let mut added = Vec::new();
    for (position, email) in emails.iter().enumerate() {
        sqlx::query("INSERT INTO registration_email_blacklist(position,email,inbox) VALUES(?,?,?)")
            .bind(position as i64)
            .bind(email)
            .bind(inbox(email).unwrap_or_else(|| email.clone()))
            .execute(&mut *db)
            .await?;
        if !old.contains(email) {
            added.push(email.clone());
        }
    }
    Ok(added)
}
async fn find(State(store): State<Store>, h: HeaderMap, body: Body<Emails>) -> Result<Response> {
    let mut tx = authorized(&store, &h, false).await?;
    let raw = body
        .map_err(|_| Error::BadUpdate)?
        .0
        .emails
        .unwrap_or_default();
    if raw.len() > MAX {
        return Err(Error::Protected("", "emails cannot exceed 20000"));
    }
    let targets = raw
        .into_iter()
        .flatten()
        .filter_map(|e| inbox(&normalized(&e)?))
        .collect();
    let items = matches(&mut tx, &targets).await?;
    Ok(success(json!({"total":items.len(),"items":items})))
}
async fn matches(db: &mut SqliteConnection, targets: &HashSet<String>) -> Result<Vec<Value>> {
    let mut items = Vec::new();
    if !targets.is_empty() {
        let probes: HashSet<_> = targets.iter().map(|email| local_probe(email)).collect();
        let mut rows=sqlx::query_as::<_,(String,String,String)>("SELECT id,email,username FROM users WHERE deleted_at IS NULL AND status='active' AND role<>'admin' AND (signup_email_probe IN (SELECT value FROM json_each(?)) OR signup_email_probe IS NULL) ORDER BY id")
            .bind(json!(probes).to_string()).fetch(db);
        while let Some((id, email, username)) = rows.try_next().await? {
            if inbox(&restore::normalized(&email)).is_some_and(|key| targets.contains(&key)) {
                items.push(json!({"id":id,"email":email,"username":username}));
            }
        }
    }
    Ok(items)
}
async fn disable(State(store): State<Store>, h: HeaderMap, body: Body<Users>) -> Result<Response> {
    let mut tx = authorized(&store, &h, true).await?;
    let ids = body
        .map_err(|_| Error::BadUpdate)?
        .0
        .user_ids
        .unwrap_or_default();
    if ids.is_empty() {
        return Err(Error::Protected("", "user_ids is required"));
    }
    if ids.len() > MAX {
        return Err(Error::Protected("", "user_ids cannot exceed 20000"));
    }
    let ids: Vec<_> = ids
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .map(|s| crate::store::storage_uuid(&s).ok_or(Error::BatchWrite))
        .collect::<Result<_>>()?;
    let affected = disable_users(&mut tx, &ids).await?;
    tx.commit().await?;
    Ok(success(json!({"affected":affected})))
}
async fn disable_users(db: &mut SqliteConnection, ids: &[String]) -> Result<u64> {
    Ok(sqlx::query("UPDATE users SET status='disabled',updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE deleted_at IS NULL AND role<>'admin' AND status<>'disabled' AND id IN (SELECT value FROM json_each(?))").bind(json!(ids).to_string()).execute(db).await?.rows_affected())
}
