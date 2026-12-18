use super::{Error, Fields, Result, Stored, take};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::HashSet;

const NORMAL: &str = "fallback_group_id";
const INVALID_REQUEST: &str = "fallback_group_id_on_invalid_request";

async fn check_chain(db: &mut SqliteConnection, source: &str, target: &str) -> Result<()> {
    let mut visited = HashSet::from([source.to_owned()]);
    let mut next = target.to_owned();
    loop {
        if !visited.insert(next.clone()) {
            return Err(Error::UpdateService);
        }
        let (restricted, parent): (bool, Option<String>) = sqlx::query_as(
            "SELECT coalesce(json_extract(config,'$.claude_code_only'),0),
                    json_extract(config,'$.fallback_group_id')
             FROM managed_groups WHERE id=? AND deleted_at IS NULL",
        )
        .bind(&next)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::GroupNotFound)?;
        if next == target && restricted {
            return Err(Error::UpdateService);
        }
        let Some(parent) = parent else {
            return Ok(());
        };
        next = parent;
    }
}

pub(super) async fn merge(
    db: &mut SqliteConnection,
    id: &str,
    row: &Stored,
    req: &mut Fields,
    cfg: &mut Value,
    creating: bool,
) -> Result<()> {
    if let Some(target) = take::<String>(req, NORMAL)? {
        if !target.is_empty() || creating {
            check_chain(db, id, &target).await?;
        }
        cfg[NORMAL] = json!((!target.is_empty()).then_some(target));
    }
    if let Some(target) = take::<String>(req, INVALID_REQUEST)? {
        cfg[INVALID_REQUEST] = json!((!target.is_empty()).then_some(target));
    }
    let Some(target) = cfg[INVALID_REQUEST].as_str() else {
        return Ok(());
    };
    if row.platform != "anthropic" || row.subscription_type == "subscription" || id == target {
        return Err(Error::UpdateService);
    }
    let eligible: bool = sqlx::query_scalar(
        "SELECT platform='anthropic' AND subscription_type<>'subscription'
            AND json_extract(config,'$.fallback_group_id_on_invalid_request') IS NULL
         FROM managed_groups WHERE id=? AND deleted_at IS NULL",
    )
    .bind(target)
    .fetch_optional(db)
    .await?
    .ok_or(Error::GroupNotFound)?;
    if !eligible {
        return Err(Error::UpdateService);
    }
    Ok(())
}
