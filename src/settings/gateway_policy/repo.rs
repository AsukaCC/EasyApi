use super::{Policy, Runtime, Version};
use sqlx::{SqliteConnection, SqlitePool};
use std::{collections::BTreeSet, sync::Arc};

impl Runtime {
    pub(crate) async fn load(pool: &SqlitePool) -> anyhow::Result<Self> {
        let (revision, raw): (i64, Option<String>) =
            sqlx::query_as("SELECT revision,policy FROM openai_gateway_policy WHERE singleton=1")
                .fetch_one(pool)
                .await?;
        let policy = raw
            .map(|s| serde_json::from_str::<Policy>(&s))
            .transpose()?;
        if let Some(p) = &policy {
            p.validate()?;
        }
        Ok(Self {
            current: Arc::new(std::sync::RwLock::new(Version {
                revision,
                policy: policy.map(Arc::new),
            })),
            pinned: None,
        })
    }
}

fn targets(p: &Policy) -> (BTreeSet<&String>, BTreeSet<&String>) {
    (
        p.shifts.iter().flat_map(|s| &s.accounts).collect(),
        p.shifts.iter().flat_map(|s| &s.groups).collect(),
    )
}

pub(super) async fn valid_targets(
    conn: &mut SqliteConnection,
    next: Option<&Policy>,
    previous: &Policy,
    simple: bool,
) -> Result<bool, sqlx::Error> {
    let Some(next) = next else { return Ok(true) };
    let (accounts, groups) = targets(next);
    let (old_accounts, old_groups) = targets(previous);
    // Orphaned references in older deployments remain editable and removable.
    let added_accounts = accounts.difference(&old_accounts).collect::<Vec<_>>();
    let added_groups = groups.difference(&old_groups).collect::<Vec<_>>();
    if simple && !added_groups.is_empty() {
        return Ok(false);
    }
    if added_accounts.is_empty() && added_groups.is_empty() {
        return Ok(true);
    }
    sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM json_each(?) j
        WHERE NOT EXISTS(SELECT 1 FROM upstream_accounts a WHERE a.id=j.value AND a.deleted_at IS NULL AND a.platform='openai'))
        AND NOT EXISTS (SELECT 1 FROM json_each(?) j
        WHERE NOT EXISTS(SELECT 1 FROM groups g WHERE g.id=j.value AND g.deleted_at IS NULL AND g.platform='openai'))"
    )
    .bind(serde_json::json!(added_accounts).to_string())
    .bind(serde_json::json!(added_groups).to_string())
    .fetch_one(conn)
    .await
}

pub(super) async fn replace(
    conn: &mut SqliteConnection,
    revision: i64,
    policy: Option<Arc<Policy>>,
) -> Result<Option<Version>, sqlx::Error> {
    let new_revision = sqlx::query_scalar(
        "UPDATE openai_gateway_policy SET revision=revision+1, policy=?
         WHERE singleton=1 AND revision=? RETURNING revision",
    )
    .bind(policy.as_deref().map(|p| serde_json::json!(p).to_string()))
    .bind(revision)
    .fetch_optional(conn)
    .await?;
    Ok(new_revision.map(|revision| Version { revision, policy }))
}

// The schedule picker never needs credentials, OAuth details or full group records.
#[derive(sqlx::FromRow, serde::Serialize)]
struct Choice {
    id: String,
    name: String,
}

pub(super) async fn choices(
    pool: &SqlitePool,
    simple: bool,
) -> Result<serde_json::Value, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let accounts = sqlx::query_as::<_, Choice>(
        "SELECT id,name FROM upstream_accounts WHERE deleted_at IS NULL AND platform='openai'
         ORDER BY name COLLATE NOCASE,id",
    )
    .fetch_all(&mut *tx)
    .await?;
    let groups=sqlx::query_as::<_,Choice>(
        "SELECT id,name FROM managed_groups WHERE deleted_at IS NULL AND platform='openai' AND NOT ?
         ORDER BY name COLLATE NOCASE,id"
    ).bind(simple).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(serde_json::json!({"accounts":accounts,"groups":groups,"allow_groups":!simple}))
}
