use super::*;
use serde::Deserialize;
use sqlx::Row;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Filters {
    user_id: String,
    group_id: String,
    platform: String,
}

pub(super) async fn list(
    db: &mut SqliteConnection,
    owner: Option<&str>,
    f: &Filters,
) -> Result<Value> {
    let mut q = sqlx::QueryBuilder::new(
        "SELECT p.*,g.name AS group_name FROM pending_subscriptions p LEFT JOIN groups g ON g.id=p.group_id AND g.deleted_at IS NULL WHERE p.status='PENDING'",
    );
    if let Some(uid) = owner {
        q.push(" AND p.user_id=")
            .push_bind(uid)
            .push(" ORDER BY p.created_at_us,p.id");
    } else {
        for (predicate, v) in [
            (" AND p.user_id=", &f.user_id),
            (" AND p.group_id=", &f.group_id),
            (" AND p.platform COLLATE NOCASE=", &f.platform),
        ] {
            if !v.trim().is_empty() {
                q.push(predicate).push_bind(v.trim());
            }
        }
        q.push(" ORDER BY p.expected_activation_us NULLS LAST,p.id");
    }
    let mut list = Vec::new();
    for r in q.build().fetch_all(db).await? {
        list.push(dto(&r)?);
    }
    Ok(Value::Array(list))
}

pub(super) fn dto(r: &sqlx::sqlite::SqliteRow) -> Result<Value> {
    let mut v = json!({});
    for k in [
        "id",
        "user_id",
        "group_id",
        "platform",
        "source_type",
        "status",
    ] {
        v[k] = r.try_get::<String, _>(k)?.into();
    }
    for k in [
        "validity_days",
        "reset_card_count",
        "reset_card_validity_days",
    ] {
        v[k] = r.try_get::<i64, _>(k)?.into();
    }
    for k in ["source_id", "activation_mode", "last_error", "notes"] {
        let s: String = r.try_get(k)?;
        if !s.is_empty() {
            v[k] = s.into();
        }
    }
    for (k, col) in [
        ("blocked_by_subscription_id", "blocked_by"),
        ("activated_subscription_id", "activated_subscription_id"),
    ] {
        if let Some(s) = r.try_get::<Option<String>, _>(col)? {
            v[k] = s.into();
        }
    }
    for (k, col) in [
        ("created_at", "created_at_us"),
        ("updated_at", "updated_at_us"),
        ("expected_activation_at", "expected_activation_us"),
        ("activated_at", "activated_at_us"),
    ] {
        if let Some(us) = r.try_get::<Option<i64>, _>(col)? {
            v[k] = stamp(us)?.into();
        }
    }
    if let Some(raw) = r.try_get::<Option<String>, _>("forfeited_subscription_ids")? {
        let ids: Vec<String> = serde_json::from_str(&raw).map_err(|_| Error::Storage)?;
        if !ids.is_empty() {
            v["forfeited_subscription_ids"] = json!(ids);
        }
    }
    if let Some(name) = r.try_get::<Option<String>, _>("group_name")? {
        v["group"] = json!({"id":v["group_id"],"name":name});
    }
    Ok(v)
}
