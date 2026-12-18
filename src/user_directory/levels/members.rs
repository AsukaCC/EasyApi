use super::{Error, Result, rules};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};
use std::collections::HashSet;

pub(super) async fn assign(
    db: &mut SqliteConnection,
    users: &[String],
    rules: &[String],
    op: &str,
) -> Result<(u64, String)> {
    if !(1..=500).contains(&users.len())
        || rules.len() > 1
        || !matches!(op, "replace" | "remove" | "add")
        || (op == "add" && rules.is_empty())
    {
        return Err(Error::InvalidLevelAssignment);
    }
    let uuid = |id: &str| {
        uuid::Uuid::parse_str(id.trim())
            .map(|u| u.to_string())
            .map_err(|_| Error::InvalidLevelAssignment)
    };
    let users = users
        .iter()
        .map(|u| uuid(u))
        .collect::<Result<HashSet<_>>>()?;
    let ids = json!(users).to_string();
    let rule = rules.first().map(|r| uuid(r)).transpose()?;
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM users WHERE id IN (SELECT value FROM json_each(?)) AND deleted_at IS NULL").bind(&ids).fetch_one(&mut *db).await?;
    if count != users.len() as i64 {
        return Err(Error::NotFound);
    }
    if let ("remove", Some(old)) = (op, rule.as_deref()) {
        let known: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_level_rules WHERE id=?)")
                .bind(old)
                .fetch_one(&mut *db)
                .await?;
        if !known {
            return Err(Error::LevelRuleNotFound);
        }
    }
    let target = match (op, rule.as_deref()) {
        ("remove", _) | (_, None) => {
            sqlx::query_scalar::<_, String>("SELECT id FROM user_level_rules WHERE is_default=1")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(Error::LevelData)?
        }
        (_, Some(id)) => id.to_owned(),
    };
    rules::enabled(db, &target).await?;
    let result = if let ("remove", Some(old)) = (op, rule) {
        sqlx::query("UPDATE user_level_assignments SET rule_id=? WHERE user_id IN (SELECT value FROM json_each(?)) AND rule_id=? AND rule_id<>?").bind(&target).bind(&ids).bind(old).bind(&target).execute(db).await?
    } else {
        sqlx::query("INSERT INTO user_level_assignments(user_id,rule_id) SELECT value,? FROM json_each(?) WHERE true ON CONFLICT(user_id) DO UPDATE SET rule_id=excluded.rule_id WHERE user_level_assignments.rule_id<>excluded.rule_id").bind(&target).bind(&ids).execute(db).await?
    };
    Ok((result.rows_affected(), target))
}
pub(super) async fn list(
    db: &mut SqliteConnection,
    id: &str,
    search: &str,
    page: i64,
    size: i64,
) -> Result<Value> {
    // The member service caps the database page independently of the public page metadata.
    let limit = size.min(200);
    let pattern = (!search.is_empty()).then(|| format!("(?i){}", regex::escape(search)));
    const MEMBERS: &str = "FROM user_level_assignments a JOIN users u ON u.id=a.user_id";
    const FILTER: &str = "WHERE a.rule_id=?1 AND u.deleted_at IS NULL
        AND (?2 IS NULL OR u.email REGEXP ?2 OR coalesce(u.username,'') REGEXP ?2)";
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) {MEMBERS} {FILTER}"))
        .bind(id)
        .bind(pattern.as_deref())
        .fetch_one(&mut *db)
        .await?;
    let rows = sqlx::query(&format!(
        "SELECT u.id,u.email,coalesce(u.username,'') AS username,u.role,u.status,
                u.concurrency,u.created_at,u.updated_at,coalesce(d.notes,'') AS notes,w.recharge_balance
         {MEMBERS}
         LEFT JOIN user_directory_profiles d ON d.user_id=u.id
         LEFT JOIN wallet_balances w ON w.user_id=u.id
         {FILTER}
         ORDER BY u.created_at COLLATE directory_time DESC,u.id DESC LIMIT ?3 OFFSET ?4"
    ))
    .bind(id)
    .bind(pattern.as_deref())
    .bind(limit)
    .bind((page - 1) * limit)
    .fetch_all(db)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        // The fixed PG member projection loads recharge only, not a full user profile.
        let zero = crate::wallet::Amount::default().text();
        let recharge = r
            .try_get::<Option<String>, _>("recharge_balance")?
            .ok_or(Error::LevelData)?;
        let mut v = crate::wallet::Balances {
            recharge_balance: recharge,
            bonus_balance: zero.clone(),
            frozen_recharge_balance: zero.clone(),
            frozen_bonus_balance: zero.clone(),
            total_recharged: zero,
        }
        .summary()
        .ok_or(Error::LevelData)?;
        for k in [
            "id",
            "email",
            "username",
            "role",
            "status",
            "created_at",
            "updated_at",
            "notes",
        ] {
            v[k] = json!(r.try_get::<Option<String>, _>(k)?.ok_or(Error::LevelData)?);
        }
        for (k, val) in [
            ("concurrency", json!(r.try_get::<i64, _>("concurrency")?)),
            ("rpm_limit", json!(0)),
            ("allowed_groups", Value::Null),
            ("last_used_at", Value::Null),
            ("balance_notify_enabled", json!(false)),
            ("balance_notify_threshold_type", json!("")),
            ("balance_notify_threshold", Value::Null),
            ("balance_notify_extra_emails", Value::Null),
        ] {
            v[k] = val;
        }
        items.push(v);
    }
    Ok(
        json!({"items":items,"page":page,"page_size":size,"total":total,"pages":(total/size+i64::from(total%size!=0)).max(1)}),
    )
}
