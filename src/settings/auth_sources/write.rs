use super::{Error, FIELDS, FORCE_EMAIL, Map, Quota, Subscription, VISIBLE, Value, json};
use crate::{decimal::Decimal, user_directory::QUOTA_PLATFORMS, wallet::Amount};
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, HashSet};

pub(in crate::settings) fn take_changes(body: &mut Map<String, Value>) -> Map<String, Value> {
    let names = VISIBLE
        .into_iter()
        .flat_map(|p| FIELDS.map(|f| format!("auth_source_default_{p}_{f}")))
        .chain(std::iter::once(FORCE_EMAIL.to_owned()));
    names
        .filter_map(|name| {
            body.remove(&name)
                .filter(|v| !v.is_null())
                .map(|v| (name, v))
        })
        .collect()
}

fn balance(value: &Value) -> Result<Value, Error> {
    let n = value.as_number().ok_or(Error::BadInput)?;
    let units = Decimal::magnitude(n)
        .and_then(|d| d.units(8))
        .ok_or(Error::BadInput)?;
    let signed = if n.as_str().starts_with('-') {
        -units
    } else {
        units
    };
    Ok(Value::Number(
        Amount::from_units(signed).ok_or(Error::BadInput)?.number(),
    ))
}

pub(in crate::settings) fn quotas(value: &Value) -> Result<Value, Error> {
    let quotas: BTreeMap<String, Option<Quota>> =
        serde_json::from_value(value.clone()).map_err(|_| Error::BadInput)?;
    for (platform, quota) in &quotas {
        if !QUOTA_PLATFORMS.contains(&platform.as_str()) {
            return Err(Error::AuthSource(
                "INVALID_DEFAULT_PLATFORM_QUOTA",
                format!("unknown platform {platform:?}"),
                None,
            ));
        }
        if let Some(q) = quota {
            for limit in [&q.daily, &q.weekly, &q.monthly].into_iter().flatten() {
                if !limit.as_f64().is_some_and(|n| n.is_finite() && n >= 0.0) {
                    return Err(Error::AuthSource(
                        "INVALID_DEFAULT_PLATFORM_QUOTA",
                        "platform quota limit must be a finite non-negative number".into(),
                        None,
                    ));
                }
            }
        }
    }
    Ok(json!(quotas))
}

pub(in crate::settings) async fn subscriptions(
    db: &mut SqliteConnection,
    value: &Value,
    normalize: bool,
) -> Result<Value, Error> {
    let items: Vec<Option<Subscription>> =
        serde_json::from_value(value.clone()).map_err(|_| Error::BadInput)?;
    let mut groups = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let (id, mut days) = item
            .map(|s| {
                (
                    s.group_id.unwrap_or_default(),
                    s.validity_days.unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        if normalize {
            if id.is_empty() || days <= 0 {
                continue;
            }
            days = days.min(36500);
        }
        if !id.is_empty() {
            if !groups.insert(id.clone()) {
                return Err(Error::AuthSource(
                    "DEFAULT_SUBSCRIPTION_GROUP_DUPLICATE",
                    "default subscription group cannot be duplicated".into(),
                    Some(id),
                ));
            }
            let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_groups WHERE id=? AND deleted_at IS NULL AND subscription_type='subscription')").bind(&id).fetch_one(&mut *db).await?;
            if !exists {
                return Err(Error::AuthSource(
                    "DEFAULT_SUBSCRIPTION_GROUP_INVALID",
                    "default subscription group must exist and be subscription type".into(),
                    Some(id),
                ));
            }
        }
        out.push(json!({"group_id":id,"validity_days":days}));
    }
    Ok(Value::Array(out))
}

pub(in crate::settings) async fn save<'a>(
    db: &mut SqliteConnection,
    changes: &'a Map<String, Value>,
    before: &Map<String, Value>,
) -> Result<Vec<&'a str>, Error> {
    let mut changed = Vec::new();
    for (name, value) in changes {
        let field = name
            .strip_prefix("auth_source_default_")
            .and_then(|s| s.split_once('_'));
        let normalized = match field {
            Some((_, "grant_on_signup" | "grant_on_first_bind")) | None if value.is_boolean() => {
                value.clone()
            }
            Some((_, "concurrency" | "bonus_validity_days")) if value.is_i64() => value.clone(),
            Some((_, "balance")) => balance(value)?,
            Some((_, "platform_quotas")) => quotas(value)?,
            Some((p, "subscriptions")) => {
                subscriptions(db, value, !matches!(p, "github" | "google")).await?
            }
            _ => return Err(Error::BadInput),
        };
        if before.get(name) != Some(&normalized) {
            changed.push(name.as_str());
        }
        let mut stored = normalized.to_string();
        if matches!(field, Some((_, "platform_quotas"))) {
            let previous: Option<String> =
                sqlx::query_scalar("SELECT value FROM auth_source_default_settings WHERE name=?")
                    .bind(name)
                    .fetch_optional(&mut *db)
                    .await?;
            stored = super::super::signup_quotas::replace_active(previous.as_deref(), &stored)?;
        }
        sqlx::query("INSERT INTO auth_source_default_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
            .bind(name).bind(stored).execute(&mut *db).await?;
    }
    Ok(changed)
}
