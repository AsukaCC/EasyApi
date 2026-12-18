//! Only identifiers and display names leave the account's key picker.
use super::{Error, Result, crypto, dto::Policy};
use crate::Store;
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use serde::Serialize;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
use zeroize::Zeroizing;

#[derive(Serialize)]
pub(crate) struct Choice {
    id: String,
    name: String,
}

#[derive(sqlx::FromRow)]
struct Candidate {
    id: String,
    name: String,
    user_id: String,
    envelope: Vec<u8>,
    policy: String,
    quota_used: String,
    active: bool,
    group_id: Option<String>,
}

impl Candidate {
    fn available(&self) -> Result<bool> {
        if !self.active {
            return Ok(false);
        }
        let policy: Policy = serde_json::from_str(&self.policy)?;
        let Some(limit) = policy.quota else {
            return Ok(true);
        };
        let limit = crate::groups::key_limit_units(limit.as_str()).ok_or(Error::Storage)?;
        let used = crate::groups::key_limit_units(&self.quota_used).ok_or(Error::Storage)?;
        Ok(limit == 0 || used < limit)
    }
}

async fn platform(db: &mut SqliteConnection, account: &str) -> Result<String> {
    sqlx::query_scalar(
        "SELECT platform FROM managed_upstream_accounts WHERE id=? AND deleted_at IS NULL",
    )
    .bind(account)
    .fetch_optional(db)
    .await?
    .ok_or(Error::Contract(
        404,
        "ACCOUNT_NOT_FOUND",
        "account not found",
    ))
}

fn candidates<'a>(
    account: &'a str,
    platform: &'a str,
    now: DateTime<Utc>,
) -> QueryBuilder<'a, Sqlite> {
    let mut q = QueryBuilder::new(
        "SELECT k.id,k.name,k.user_id,k.envelope,k.policy,k.quota_used,
        (k.status='active' AND (k.expires_at IS NULL OR k.expires_at COLLATE directory_time>=",
    );
    q.push_bind(now.to_rfc3339())
        .push(
            ")) active,
        (SELECT g.id FROM json_each(CASE WHEN json_array_length(k.ordered_groups)>0
          THEN k.ordered_groups ELSE json_array(k.group_id) END) b
         JOIN managed_groups g ON g.id=b.value JOIN upstream_account_groups ag ON ag.group_id=g.id
         WHERE ag.account_id=",
        )
        .push_bind(account)
        .push(
            " AND g.deleted_at IS NULL AND g.status='active'
          AND g.platform=",
        )
        .push_bind(platform)
        .push(
            " ORDER BY b.key LIMIT 1) group_id
         FROM personal_keys k WHERE k.deleted_at IS NULL",
        );
    q
}

pub(crate) async fn selected(
    db: &mut SqliteConnection,
    owner: &str,
    account: &str,
    key: &str,
    now: DateTime<Utc>,
) -> Result<String> {
    let platform = platform(db, account).await?;
    if key.trim().is_empty() {
        return Err(Error::Contract(
            400,
            "FINGERPRINT_API_KEY_REQUIRED",
            "Select an API key",
        ));
    }
    let key = uuid::Uuid::parse_str(key)
        .map_err(|_| super::MISSING)?
        .to_string();
    let row: Candidate = candidates(account, &platform, now)
        .push(" AND k.id=")
        .push_bind(key)
        .build_query_as()
        .fetch_optional(db)
        .await?
        .ok_or(super::MISSING)?;
    if row.user_id != owner {
        return Err(Error::Contract(
            403,
            "FINGERPRINT_API_KEY_FORBIDDEN",
            "API key does not belong to the current user",
        ));
    }
    if !row.available()? {
        return Err(Error::Contract(
            400,
            "FINGERPRINT_API_KEY_INACTIVE",
            "API key is disabled, expired or exhausted",
        ));
    }
    row.group_id.ok_or(Error::Contract(
        400,
        "FINGERPRINT_API_KEY_PLATFORM",
        "API key has no active group containing this account and platform",
    ))
}

pub(crate) async fn choices(
    db: &mut SqliteConnection,
    store: &Store,
    owner: &str,
    account: &str,
    search: &str,
    now: DateTime<Utc>,
) -> Result<Vec<Choice>> {
    let platform = platform(db, account).await?;
    let mut query = candidates(account, &platform, now);
    query
        .push(" AND k.user_id=")
        .push_bind(owner)
        .push(" ORDER BY k.id DESC");
    let mut rows = query.build_query_as::<Candidate>().fetch(db);
    let needle = Zeroizing::new(search.to_lowercase());
    let mut items = Vec::new();
    while let Some(row) = rows.try_next().await? {
        if row.group_id.is_none() || !row.available()? {
            continue;
        }
        if !needle.is_empty() && !row.name.to_lowercase().contains(needle.as_str()) {
            let mut key = Zeroizing::new(crypto::unwrap(&store.1, owner, &row.id, &row.envelope)?);
            key.make_ascii_lowercase();
            if !key.contains(needle.as_str()) {
                continue;
            }
        }
        items.push(Choice {
            id: row.id,
            name: row.name,
        });
    }
    Ok(items)
}
