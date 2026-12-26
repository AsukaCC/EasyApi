use super::*;
use sqlx::Row;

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
