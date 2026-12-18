use super::{Error, Result};
use crate::{accounts::mapped_model_names, auth::keys::Keys};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::{BTreeSet, HashSet};

// Model IDs from the fixed EasySub2api 385a7400 backend (MIT; see the root LICENSE).
// Source: pkg/openai/constants.go.
const OPENAI: &[&str] = &[
    "gpt-5.6-sol",
    "gpt-6.2-sol",
    "gpt-6.3-astra",
    "gpt-6.2-astra",
    "gpt-6.1-terra",
    "gpt-6.1-sol",
    "gpt-6-astra",
    "gpt-6-sol",
    "gpt-6-luna",
    "gpt-6",
    "gpt-5.6",
    "gpt-5.6-terra",
    "gpt-5.6-luna",
    "gpt-5.3-codex-spark",
    "codex-auto-review",
    "gpt-5.2",
    "gpt-image-1",
    "gpt-image-1.5",
    "gpt-image-2",
    "gpt-image-2.5-flare",
    "gpt-image-2.5-sunburst",
    "gpt-image-2.6-flare",
    "gpt-image-2.6-sunburst",
];
pub(crate) fn defaults(platform: &str) -> Vec<String> {
    if matches!(platform, "openai") {
        OPENAI.iter().copied().map(str::to_owned).collect()
    } else {
        Vec::new()
    }
}

pub(super) async fn list(
    db: &mut SqliteConnection,
    keys: &Keys,
    id: uuid::Uuid,
    requested: &str,
    dynamic: bool,
    restricted: Option<&crate::settings::ScopedKeyPolicy>,
) -> Result<Vec<String>> {
    let id = id.to_string();
    let stored: String =
        sqlx::query_scalar("SELECT platform FROM managed_groups WHERE id=? AND deleted_at IS NULL")
            .bind(&id)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(if restricted.is_some() {
                Error::GroupNotVisible
            } else {
                Error::GroupNotFound
            })?;
    if let Some(policy) = restricted {
        if !policy.allows_model_candidates(Some((&id, &stored))) {
            return Err(Error::GroupNotVisible);
        }
        if !dynamic && !requested.is_empty() && requested != stored {
            return Err(Error::BadUpdate("候选模型平台必须与分组一致"));
        }
    }
    let platform = if dynamic {
        &stored
    } else if !requested.is_empty() {
        requested
    } else {
        &stored
    };
    if !matches!(platform.as_ref(), "openai") {
        return Ok(Vec::new());
    }
    let mut models = if dynamic {
        billing_targets(db, &id, platform).await?
    } else {
        BTreeSet::new()
    };
    let mut targets = BTreeSet::new();
    let mut out = if dynamic {
        Vec::new()
    } else {
        defaults(platform)
    };
    let mut seen: HashSet<String> = out.iter().cloned().collect();
    let mut rows = sqlx::query_as::<_,(String, String, Option<Vec<u8>>)>("
        SELECT a.id,a.platform,d.envelope FROM upstream_account_groups ag
        JOIN managed_upstream_accounts a ON ag.account_id=a.id
        LEFT JOIN upstream_account_data d ON a.id=d.account_id
        WHERE ag.group_id=?1 AND a.deleted_at IS NULL
          AND a.platform=?2
          AND (d.account_id IS NULL OR (d.status='active' AND d.schedulable=1
               AND coalesce(d.rate_limit_reset_at,0)<=unixepoch() AND coalesce(d.overload_until,0)<=unixepoch()
               AND coalesce(d.temp_unschedulable_until,0)<=unixepoch() AND (d.auto_pause=0 OR d.expires_at IS NULL OR d.expires_at>unixepoch())))
        ORDER BY d.priority,a.id").bind(&id).bind(platform).fetch(db);
    while let Some((id, family, envelope)) = rows.try_next().await? {
        if dynamic {
            if !crate::accounts::managed_platform(&family) {
                continue;
            }
            crate::accounts::billing_models(
                keys,
                &id,
                &family,
                envelope.as_deref().ok_or(Error::Data)?,
                |source, target| {
                    if let Some(source) = source {
                        if let Some(prefix) = source.strip_suffix('*') {
                            models.retain(|m| !m.starts_with(prefix));
                        } else {
                            models.remove(source);
                        }
                    }
                    add(&mut targets, target);
                },
            )
            .map_err(|_| Error::Data)?;
            continue;
        }
        let names = mapped_model_names(keys, &id, &envelope.ok_or(Error::Data)?)
            .map_err(|_| Error::Data)?;
        out.extend(names.into_iter().filter(|s| seen.insert(s.clone())));
    }
    if dynamic {
        // Account mappings are parallel. A target from one account must survive
        // another account's wildcard, regardless of their scheduling priorities.
        models.append(&mut targets);
        return Ok(models.into_iter().collect());
    }
    Ok(out)
}

fn add(models: &mut BTreeSet<String>, name: &str) {
    let name = name.trim();
    if !name.is_empty() && !name.contains('*') {
        models.insert(name.to_owned());
    }
}

async fn billing_targets(
    db: &mut SqliteConnection,
    id: &str,
    platform: &str,
) -> Result<BTreeSet<String>> {
    let mut models = BTreeSet::new();
    let platforms = &["openai"];
    models.extend(defaults(platform));
    let (admin, forwarding): (String, String) = sqlx::query_as(
        "SELECT coalesce(admin_config,'{}'), coalesce(model_forwarding,'{}') FROM managed_groups WHERE id=?",
    ).bind(id).fetch_one(&mut *db).await?;
    let config: Value = serde_json::from_str(&admin)?;
    let mut add_list = |list: &Value| {
        for name in list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            add(&mut models, name);
        }
    };
    add_list(&config["models_list_config"]["models"]);
    for price in config["model_pricing"].as_array().into_iter().flatten() {
        add_list(&price["models"]);
    }
    if let Some(routes) = config["model_routing"].as_object() {
        for name in routes.keys() {
            add(&mut models, name);
        }
    }
    // Each layer removes its own sources before introducing any targets.
    let rules = serde_json::from_str(&forwarding)?;
    models.retain(|name| super::forwarded_model(&rules, name).is_none());
    for target in rules.values() {
        add(&mut models, target);
    }
    let channel = crate::model_channels::routing(db, Some(id)).await?;
    models.retain(|m| !platforms.iter().any(|p| channel.mapped(p, m).is_some()));
    for &family in platforms {
        for target in channel.targets(family) {
            add(&mut models, target);
        }
    }
    Ok(models)
}
