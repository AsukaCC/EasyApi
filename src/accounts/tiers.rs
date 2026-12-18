use super::{Result, crypto, dto::PrivateFields};
use crate::{
    Store,
    auth::{Admin, keys::Keys},
    proxies,
};
use axum::{
    extract::{Query, State},
    response::Response,
};
use chrono::{DateTime, Duration};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;

pub(super) fn normalize(value: &str) -> String {
    value
        .split(|c: char| c.is_whitespace() || matches!(c, '_' | '-' | '/'))
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join("_")
}

fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        v @ (Value::Number(_) | Value::Bool(_)) => Some(v.to_string()),
        _ => None,
    }
}

fn heavy(snapshot: &Value, timestamp: &str) -> bool {
    let observed = [
        "plan_from_45_responses_at",
        "last_headers_seen_at",
        "updated_at",
    ]
    .iter()
    .find_map(|key| text(snapshot.get(key)))
    .and_then(|v| DateTime::parse_from_rfc3339(&v).ok());
    let (Some(observed), Ok(now)) = (observed, DateTime::parse_from_rfc3339(timestamp)) else {
        return false;
    };
    let age = now - observed;
    if age < -Duration::minutes(5) || age > Duration::hours(24) {
        return false;
    }
    let model = snapshot["model"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    let reaches = |key: &str, threshold: u64| {
        let Some(raw) = text(snapshot[key].get("limit")) else {
            return false;
        };
        let (whole, fraction) = raw.split_once('.').unwrap_or((&raw, "0"));
        if whole.is_empty()
            || fraction.is_empty()
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|c| c.is_ascii_digit())
        {
            return false;
        }
        // An all-digit integer that overflows u64 exceeds both quota thresholds.
        whole.parse::<u64>().unwrap_or(u64::MAX) >= threshold
    };
    normalize(snapshot["plan_from_45_responses"].as_str().unwrap_or("")) == "supergrok_heavy"
        || ((model == "grok-4.5" || model.starts_with("grok-4.5-"))
            && (reaches("requests", 8300) || reaches("tokens", 53000000)))
}

pub(super) fn resolve(platform: &str, fields: &PrivateFields, timestamp: &str) -> String {
    let cred = |key: &str| text(fields.credentials.get(key));
    let extra = |key: &str| fields.extra.as_ref().and_then(|m| m.get(key));
    let raw = match platform {
        "gemini" => cred("tier_id")
            .or_else(|| cred("plan_type"))
            .or_else(|| text(extra("subscription_tier"))),
        "grok" => {
            let tier = normalize(&cred("subscription_tier").unwrap_or_default());
            let billing = || extra("grok_billing_snapshot").and_then(|v| text(v.get("plan")));
            match tier.as_str() {
                "supergrokpro" => {
                    if extra("grok_usage_snapshot")
                        .or_else(|| extra("grok_quota_snapshot"))
                        .is_some_and(|v| heavy(v, timestamp))
                    {
                        return "supergrok_heavy".into();
                    }
                    billing().or_else(|| Some("supergrok".into()))
                }
                "" => billing()
                    .or_else(|| {
                        extra("grok_usage_snapshot").and_then(|v| text(v.get("subscription_tier")))
                    })
                    .or_else(|| {
                        extra("grok_quota_snapshot").and_then(|v| text(v.get("subscription_tier")))
                    })
                    .or_else(|| text(extra("subscription_tier")))
                    .or_else(|| cred("plan_type")),
                _ => return tier,
            }
        }
        _ => cred("plan_type")
            .or_else(|| cred("chatgpt_plan_type"))
            .or_else(|| cred("subscription_tier"))
            .or_else(|| text(extra("subscription_tier")))
            .or_else(|| text(extra("plan_type"))),
    };
    normalize(raw.as_deref().unwrap_or(""))
}

/// Keep the account-list index and shadow scheduler notifications in the caller's transaction.
pub(super) async fn save(db: &mut sqlx::SqliteConnection, id: &str, resolved: &str) -> Result<()> {
    let inherited: Option<String> = sqlx::query_scalar(
        "SELECT coalesce(p.subscription_tier,'') FROM managed_upstream_accounts a
         LEFT JOIN upstream_account_data p ON p.account_id=a.parent_account_id
         WHERE a.id=? AND a.parent_account_id IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?;
    let tier = inherited.as_deref().unwrap_or(resolved);
    sqlx::query(
        "UPDATE upstream_account_data SET subscription_tier=?2
        WHERE account_id=?1 AND subscription_tier IS NOT ?2",
    )
    .bind(id)
    .bind(tier)
    .execute(&mut *db)
    .await?;
    if inherited.is_none() {
        let shadows: Vec<String> = sqlx::query_scalar(
            "UPDATE upstream_account_data SET subscription_tier=?2,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE account_id IN (SELECT id FROM managed_upstream_accounts WHERE parent_account_id=?1 AND quota_dimension='spark' AND deleted_at IS NULL)
             AND subscription_tier IS NOT ?2 RETURNING account_id"
        ).bind(id).bind(tier).fetch_all(&mut *db).await?;
        for shadow in shadows {
            super::record_change(db, &shadow).await?;
        }
    }
    Ok(())
}

pub(crate) async fn backfill(
    pool: &SqlitePool,
    keys: &Keys,
) -> std::result::Result<(), sqlx::Error> {
    let mut cursor = String::new();
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let rows:Vec<(String,String,Vec<u8>,String)>=sqlx::query_as("SELECT a.id,a.platform,d.envelope,d.created_at FROM upstream_account_data d JOIN managed_upstream_accounts a ON d.account_id=a.id WHERE a.parent_account_id IS NULL AND d.subscription_tier IS NULL AND a.id>? ORDER BY a.id LIMIT 16").bind(&cursor).fetch_all(&mut *tx).await?;
        if rows.is_empty() {
            sqlx::query("UPDATE upstream_account_data AS d SET subscription_tier=p.subscription_tier FROM managed_upstream_accounts a JOIN upstream_account_data p ON p.account_id=a.parent_account_id WHERE d.account_id=a.id AND d.subscription_tier IS NULL AND p.subscription_tier IS NOT NULL").execute(&mut *tx).await?;
            tx.commit().await?;
            break;
        }
        for (id, platform, sealed, created) in rows {
            if let Ok(fields) = crypto::open(keys, &id, &sealed) {
                sqlx::query(
                    "UPDATE upstream_account_data SET subscription_tier=? WHERE account_id=?",
                )
                .bind(resolve(&platform, &fields, &created))
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            }
            cursor = id;
        }
        tx.commit().await?;
    }
    Ok(())
}

#[derive(Default, Deserialize)]
pub(super) struct Platform {
    #[serde(default)]
    platform: String,
}

pub(super) async fn summary(
    State(store): State<Store>,
    Admin(who): Admin,
    Query(query): Query<Platform>,
) -> Result<Response> {
    let platform = query.platform.trim().to_lowercase();
    let mut tx = store.0.begin().await?;
    proxies::admin(&mut tx, &who).await?;
    let rows:Vec<(String,i64)>=sqlx::query_as("SELECT coalesce(d.subscription_tier,''),count(*) FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.deleted_at IS NULL AND (?1='' OR a.platform=?1) GROUP BY coalesce(d.subscription_tier,'') ORDER BY 1").bind(&platform).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let mut result = Vec::with_capacity(rows.len());
    for (tier, count) in rows {
        let mut item = if tier.is_empty() {
            json!({"value":"__unrecognized__","label":"Unrecognized"})
        } else {
            let label = tier
                .split('_')
                .map(|word| {
                    let mut chars = word.chars();
                    chars
                        .next()
                        .map(|c| format!("{}{}", c.to_uppercase(), chars.as_str()))
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" ");
            json!({"value":tier,"label":label})
        };
        item["account_count"] = count.into();
        if !platform.is_empty() {
            item["platform"] = json!(platform)
        }
        result.push(item);
    }
    Ok(proxies::success(json!(result)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grok_heavy_requires_recent_qualifying_evidence() {
        let now = "2026-11-23T12:00:00Z";
        let mut snapshot = json!({"updated_at":"2026-11-22T12:00:00Z","model":"grok-4.5-test","requests":{"limit":"8300.00"}});
        assert!(heavy(&snapshot, now));
        snapshot["requests"]["limit"] = json!("8299.99999999999999");
        assert!(!heavy(&snapshot, now));
        snapshot["tokens"] = json!({"limit":"18446744073709551616"});
        assert!(heavy(&snapshot, now));
        snapshot["updated_at"] = json!("2026-11-22T11:59:59Z");
        assert!(!heavy(&snapshot, now));
        snapshot["updated_at"] = json!("2026-11-23T12:05:01Z");
        assert!(!heavy(&snapshot, now));
    }
}
