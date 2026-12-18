//! Retain validated term fields, not arbitrary historic admin profiles.
use chrono::DateTime;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub(super) fn parse(v: &Value) -> Option<Value> {
    let mut out = json!({});
    for k in ["id", "group_id", "user_id", "assigned_by"] {
        let value = v.get(k)?;
        if !(k == "assigned_by" && value.is_null()) {
            Uuid::parse_str(value.as_str()?).ok()?;
        }
        out[k] = value.clone();
    }
    if !matches!(v["status"].as_str()?, "active" | "suspended") || !v["revoked_at"].is_null() {
        return None;
    }
    out["status"] = v["status"].clone();
    out["notes"] = json!(v["notes"].as_str()?);
    for k in [
        "starts_at",
        "expires_at",
        "created_at",
        "updated_at",
        "assigned_at",
        "daily_window_start",
        "weekly_window_start",
        "monthly_window_start",
    ] {
        let value = v.get(k)?;
        if !(k.ends_with("_window_start") && value.is_null()) {
            DateTime::parse_from_rfc3339(value.as_str()?).ok()?;
        }
        out[k] = value.clone();
    }
    if DateTime::parse_from_rfc3339(out["expires_at"].as_str()?).ok()?
        <= DateTime::parse_from_rfc3339(out["updated_at"].as_str()?).ok()?
    {
        return None;
    }
    for period in ["daily", "weekly", "monthly"] {
        let usd = format!("{period}_usage_usd");
        let pts = format!("{period}_usage_points");
        if !v[&usd].is_number() || v[&usd] != v[&pts] {
            return None;
        }
        out[&usd] = v[&usd].clone();
        out[&pts] = v[&pts].clone();
    }
    // Extend returns a repository DTO, not the enriched reset-card summary from GET.
    let cards = json!({"available_count":0,"consumed_count":0,"expired_count":0,"next_expiry_at":null,"expiry_breakdown":[]});
    if v["reset_cards"] != cards {
        return None;
    }
    out["reset_cards"] = cards;
    for (k, owner) in [
        ("user", "user_id"),
        ("assigned_by_user", "assigned_by"),
        ("group", "group_id"),
    ] {
        if let Some(nested) = v.get(k) {
            if !nested.is_object() || nested["id"].as_str()? != out[owner].as_str()? {
                return None;
            }
            out[k] = json!(hex::encode(Sha256::digest(nested.to_string())));
        }
    }
    Some(out)
}
