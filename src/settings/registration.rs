use super::Error;
use crate::Store;
use serde::Serialize;
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, HashMap, HashSet};

const SUFFIXES: &str = "registration_email_suffix_whitelist";
const VISIBLE: &str = "affiliate_user_visible";
const BONUS_DAYS: &str = "bonus_balance_default_validity_days";
const CONCURRENCY: &str = "default_concurrency";
const RPM: &str = "default_user_rpm_limit";
impl Store {
    pub const REGISTRATION_SETTINGS: [&'static str; 12] = [
        "registration_enabled",
        "email_verify_enabled",
        SUFFIXES,
        "registration_email_domain_quota_enabled",
        "promo_code_enabled",
        "password_reset_enabled",
        "invitation_code_enabled",
        VISIBLE,
        BONUS_DAYS,
        super::signup_quotas::KEY,
        CONCURRENCY,
        RPM,
    ];
}

#[derive(Serialize)]
pub(super) struct UserLimits {
    pub(super) default_concurrency: i64,
    pub(super) default_user_rpm_limit: i64,
}

pub(super) fn deployment_concurrency() -> i64 {
    std::env::var("DEFAULT_USER_CONCURRENCY")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5)
}

pub(super) async fn user_limits(db: &mut SqliteConnection) -> Result<UserLimits, sqlx::Error> {
    let (concurrency, rpm): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT (SELECT value FROM registration_settings WHERE name=?),
                (SELECT value FROM registration_settings WHERE name=?)",
    )
    .bind(CONCURRENCY)
    .bind(RPM)
    .fetch_one(db)
    .await?;
    Ok(UserLimits {
        default_concurrency: concurrency
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(deployment_concurrency),
        default_user_rpm_limit: rpm.and_then(|v| v.parse().ok()).unwrap_or(0).max(0),
    })
}

pub(crate) async fn bonus_validity_days(db: &mut SqliteConnection) -> Result<i64, sqlx::Error> {
    let value: Option<String> =
        sqlx::query_scalar("SELECT value FROM registration_settings WHERE name=?")
            .bind(BONUS_DAYS)
            .fetch_optional(db)
            .await?;
    Ok(value
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(90))
}

#[derive(Serialize)]
pub(crate) struct Policy {
    pub(crate) registration_enabled: bool,
    pub(crate) email_verify_enabled: bool,
    pub(crate) registration_email_suffix_whitelist: Vec<String>,
    pub(crate) registration_email_domain_quota_enabled: bool,
    promo_code_enabled: bool,
    password_reset_enabled: bool,
    pub(crate) invitation_code_enabled: bool,
}

fn suffixes(items: Vec<Option<String>>, strict: bool) -> Result<Vec<String>, Error> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for item in items.into_iter().flatten() {
        let value = item.trim().to_lowercase();
        if value.is_empty() {
            continue;
        }
        let (prefix, domain) = match value.strip_prefix("*.") {
            Some(domain) => ("*.", domain),
            None => ("@", value.strip_prefix('@').unwrap_or(&value)),
        };
        let valid = domain.contains('.')
            && domain.split('.').all(|label| {
                let b = label.as_bytes();
                (1..=63).contains(&b.len())
                    && b[0].is_ascii_alphanumeric()
                    && b[b.len() - 1].is_ascii_alphanumeric()
                    && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
            });
        if !valid {
            if strict {
                return Err(Error::AuthSource(
                    "INVALID_REGISTRATION_EMAIL_SUFFIX_WHITELIST",
                    format!("invalid email suffix: {item:?}"),
                    None,
                ));
            }
            continue;
        }
        let normalized = format!("{prefix}{domain}");
        if seen.insert(normalized.clone()) {
            result.push(normalized);
        }
    }
    Ok(result)
}

#[derive(Serialize)]
pub(crate) struct Affiliate {
    pub affiliate_enabled: bool,
    pub affiliate_user_visible: bool,
}

pub(crate) async fn affiliate(db: &mut SqliteConnection) -> Result<Affiliate, sqlx::Error> {
    let (enabled,visible):(bool,Option<String>)=sqlx::query_as("SELECT EXISTS(SELECT 1 FROM wallet_recharge_policy WHERE affiliate_enabled=1),(SELECT value FROM registration_settings WHERE name='affiliate_user_visible')").fetch_one(db).await?;
    Ok(Affiliate {
        affiliate_enabled: enabled,
        affiliate_user_visible: enabled
            && visible.is_none_or(|v| v.trim().is_empty() || v == "true"),
    })
}

pub(crate) async fn effective(db: &mut SqliteConnection) -> Result<Policy, sqlx::Error> {
    let visible = affiliate(db).await?.affiliate_user_visible;
    read(db, visible).await
}

pub(crate) async fn read(
    db: &mut SqliteConnection,
    affiliate_visible: bool,
) -> Result<Policy, sqlx::Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM registration_settings")
            .fetch_all(&mut *db)
            .await?;
    let rows: HashMap<_, _> = rows.into_iter().collect();
    let get = |name: &str| rows.get(name).map(String::as_str).unwrap_or("");
    let verify = get("email_verify_enabled") == "true";
    Ok(Policy {
        registration_enabled: get("registration_enabled") == "true",
        email_verify_enabled: verify,
        registration_email_suffix_whitelist: suffixes(
            serde_json::from_str(get(SUFFIXES)).unwrap_or_default(),
            false,
        )
        .unwrap_or_default(),
        registration_email_domain_quota_enabled: get("registration_email_domain_quota_enabled")
            == "true",
        promo_code_enabled: get("promo_code_enabled") != "false",
        password_reset_enabled: verify && get("password_reset_enabled") == "true",
        invitation_code_enabled: get("invitation_code_enabled") == "true" && affiliate_visible,
    })
}

pub(super) type Patch = BTreeMap<&'static str, String>;
pub(super) fn take_changes(body: &mut Map<String, Value>) -> Result<Patch, Error> {
    let mut patch = Patch::new();
    for name in Store::REGISTRATION_SETTINGS
        .into_iter()
        .filter(|k| *k != VISIBLE)
    {
        let Some(value) = body.remove(name) else {
            continue;
        };
        let text = if matches!(name, CONCURRENCY | RPM) {
            let number = serde_json::from_value::<Option<i64>>(value)
                .map_err(|_| Error::BadInput)?
                .unwrap_or_default();
            (if name == CONCURRENCY {
                number.max(1)
            } else {
                number
            })
            .to_string()
        } else if name == super::signup_quotas::KEY {
            if value.is_null() {
                continue;
            }
            super::auth_sources::validated_quotas(&value)?.to_string()
        } else if name == BONUS_DAYS {
            let days: Option<i64> = serde_json::from_value(value).map_err(|_| Error::BadInput)?;
            let Some(days) = days.filter(|d| *d > 0) else {
                continue;
            };
            days.to_string()
        } else if name == SUFFIXES {
            let items: Option<Vec<Option<String>>> =
                serde_json::from_value(value).map_err(|_| Error::BadInput)?;
            serde_json::to_string(&suffixes(items.unwrap_or_default(), true)?)
                .map_err(|_| Error::Unavailable)?
        } else {
            match value {
                Value::Bool(b) => b,
                Value::Null => false,
                _ => return Err(Error::BadInput),
            }
            .to_string()
        };
        patch.insert(name, text);
    }
    Ok(patch)
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Affiliate,
    changes: &super::Changes,
) -> Result<Vec<&'static str>, Error> {
    let mut changed = Vec::new();
    let enabled = changes
        .affiliate_enabled
        .unwrap_or(before.affiliate_enabled);
    if !enabled && changes.affiliate_user_visible == Some(true) {
        return Err(Error::Visibility);
    }
    if enabled != before.affiliate_enabled {
        let result =
            sqlx::query("UPDATE wallet_recharge_policy SET affiliate_enabled=? WHERE singleton=1")
                .bind(enabled)
                .execute(&mut *db)
                .await?;
        if result.rows_affected() != 1 {
            return Err(Error::Unavailable);
        }
        changed.push("affiliate_enabled");
    }
    let visible = enabled
        && changes
            .affiliate_user_visible
            .unwrap_or(before.affiliate_user_visible);
    let mut patch = changes.registration.clone();
    if changes.affiliate_user_visible.is_some() || changes.affiliate_enabled == Some(false) {
        patch.insert(VISIBLE, visible.to_string());
    }
    if !visible {
        if let Some(requested) = patch.get_mut("invitation_code_enabled") {
            *requested = "false".into();
        } else {
            let cleared = sqlx::query("UPDATE registration_settings SET value='false' WHERE name='invitation_code_enabled' AND value='true'")
                .execute(&mut *db).await?;
            if cleared.rows_affected() != 0 {
                changed.push("invitation_code_enabled");
            }
        }
    }
    for (name, mut value) in patch {
        if name == super::signup_quotas::KEY {
            let previous: Option<String> =
                sqlx::query_scalar("SELECT value FROM registration_settings WHERE name=?")
                    .bind(name)
                    .fetch_optional(&mut *db)
                    .await?;
            value = super::signup_quotas::replace_active(previous.as_deref(), &value)?;
        }
        let result=sqlx::query("INSERT INTO registration_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value").bind(name).bind(value).execute(&mut *db).await?;
        if result.rows_affected() > 0 {
            changed.push(name);
        }
    }
    Ok(changed)
}
