use super::{CreateRule, Error, Result, UpdateRule, tiers};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};

fn project(
    row: &sqlx::sqlite::SqliteRow,
    tiers: Option<&[Value]>,
    default: bool,
    members: i64,
    references: i64,
) -> Result<Value> {
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?, "name":row.try_get::<&str,_>("name")?,
        "enabled":row.try_get::<bool,_>("enabled")?, "is_default":default,
        "window_days":row.try_get::<i64,_>("window_days")?, "created_at":row.try_get::<Option<&str>,_>("created_at")?,
        "updated_at":row.try_get::<Option<&str>,_>("updated_at")?, "assigned_user_count":members,
        "reference_count":references, "tiers":tiers,
    }))
}

pub(super) async fn list(db: &mut SqliteConnection, id: Option<&str>) -> Result<Vec<Value>> {
    let mut query = sqlx::QueryBuilder::new(
        "SELECT r.*, (SELECT count(*) FROM user_level_assignments a
        WHERE a.rule_id=r.id) AS members FROM user_level_rules r",
    );
    if let Some(id) = id {
        query.push(" WHERE r.id=").push_bind(id);
    }
    query.push(" ORDER BY r.created_at COLLATE directory_time DESC,r.id DESC");
    let rows = query.build().fetch_all(&mut *db).await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<&str> = rows
        .iter()
        .map(|row| row.try_get("id"))
        .collect::<std::result::Result<_, _>>()?;
    let ids = json!(ids).to_string();
    let tiers = tiers::grouped(db, &ids).await?;
    let references: std::collections::HashMap<String,i64> = sqlx::query_as::<_,(String,i64)>(
        "SELECT t.rule_id,count(*) FROM level_tier_references r JOIN user_level_tiers t ON t.id=r.tier_id
         WHERE t.rule_id IN (SELECT value FROM json_each(?)) GROUP BY t.rule_id"
    ).bind(ids).fetch_all(db).await?.into_iter().collect();
    rows.iter()
        .map(|row| {
            let id: &str = row.try_get("id")?;
            let members = row.try_get("members")?;
            let default: bool = row.try_get("is_default")?;
            let total = members + i64::from(default) + references.get(id).copied().unwrap_or(0);
            project(
                row,
                tiers.get(id).map(Vec::as_slice),
                default,
                members,
                total,
            )
        })
        .collect()
}

pub(super) async fn one(db: &mut SqliteConnection, id: &str) -> Result<Value> {
    list(db, Some(id))
        .await?
        .pop()
        .ok_or(Error::LevelRuleNotFound)
}

pub(super) async fn for_user(db: &mut SqliteConnection, user: &str) -> Result<Option<Vec<Value>>> {
    let rule = sqlx::query(
        "SELECT r.* FROM user_level_assignments a JOIN user_level_rules r ON r.id=a.rule_id
        WHERE a.user_id=?",
    )
    .bind(user)
    .fetch_optional(&mut *db)
    .await?;
    let Some(rule) = rule else { return Ok(None) };
    let tiers = tiers::read(db, rule.try_get("id")?).await?;
    let tiers = (!tiers.is_empty()).then_some(tiers.as_slice());
    Ok(Some(vec![project(&rule, tiers, false, 0, 0)?]))
}

pub(super) fn name(raw: &str) -> Result<&str> {
    let s = raw.trim();
    if s.is_empty() || s.chars().count() > 100 {
        Err(Error::InvalidLevelRule)
    } else {
        Ok(s)
    }
}
fn window(n: Option<i64>, default: i64) -> Result<i64> {
    match n.unwrap_or(0) {
        0 => Ok(default),
        n @ (7 | 14 | 30) => Ok(n),
        _ => Err(Error::InvalidLevelRule),
    }
}
pub(super) async fn create(db: &mut SqliteConnection, input: CreateRule) -> Result<Value> {
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO user_level_rules(id,name,window_days,enabled,is_default,created_at,updated_at) VALUES(?,?,?,1,0,strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))").bind(&id).bind(name(&input.name)?).bind(window(input.window_days,7)?).execute(&mut *db).await?;
    sqlx::query("INSERT INTO user_level_tiers(id,rule_id,name,sort_order,min_spend,multiplier_units,created_at,updated_at) SELECT ?,id,'Base',0,'0',10000,created_at,updated_at FROM user_level_rules WHERE id=?").bind(uuid::Uuid::now_v7().to_string()).bind(&id).execute(&mut *db).await?;
    one(db, &id).await
}
pub(super) async fn update(
    db: &mut SqliteConnection,
    id: &str,
    input: UpdateRule,
) -> Result<Value> {
    let (old_name,days,enabled,default,n)=sqlx::query_as::<_,(String,i64,bool,bool,i64)>("SELECT name,window_days,enabled,is_default,(SELECT count(*) FROM user_level_assignments WHERE rule_id=r.id) FROM user_level_rules r WHERE id=?").bind(id).fetch_optional(&mut *db).await?.ok_or(Error::LevelRuleNotFound)?;
    let name = name(
        input
            .name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&old_name),
    )?;
    let days = window(input.window_days, days)?;
    let enabled = input.enabled.unwrap_or(enabled);
    if !enabled {
        protect(default, n)?;
    }
    let row = sqlx::query("UPDATE user_level_rules SET name=?,window_days=?,enabled=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? RETURNING *")
        .bind(name).bind(days).bind(enabled).bind(id).fetch_one(&mut *db).await?;
    let now: &str = row.try_get("updated_at")?;
    let tiers = if let Some(input) = input.tiers {
        tiers::replace(db, id, input, now).await?
    } else {
        // The source rewrites the unchanged tier rows on a metadata-only save.
        sqlx::query("UPDATE user_level_tiers SET created_at=?1,updated_at=?1 WHERE rule_id=?2")
            .bind(now)
            .bind(id)
            .execute(&mut *db)
            .await?;
        tiers::read(db, id).await?
    };
    project(&row, Some(&tiers), default, 0, 0)
}
fn protect(default: bool, n: i64) -> Result<()> {
    if default {
        Err(Error::LevelDefaultProtected)
    } else if n > 0 {
        Err(Error::LevelRuleHasMembers)
    } else {
        Ok(())
    }
}
pub(super) async fn check_reference_source(db: &mut SqliteConnection) -> Result<()> {
    let ready:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE singleton=1 AND (native_dispatch=1 OR EXISTS(SELECT 1 FROM legacy_level_ref_manifest r JOIN legacy_usage_manifest u USING(singleton,source_id) WHERE r.singleton=1 AND r.source_rows=(SELECT count(*) FROM legacy_level_tier_refs))))").fetch_one(db).await?;
    if ready { Ok(()) } else { Err(Error::LevelData) }
}
pub(super) async fn delete(db: &mut SqliteConnection, id: &str) -> Result<()> {
    let (default,members)=sqlx::query_as::<_,(bool,i64)>("SELECT is_default,(SELECT count(*) FROM user_level_assignments WHERE rule_id=r.id) FROM user_level_rules r WHERE id=?").bind(id).fetch_optional(&mut *db).await?.ok_or(Error::LevelRuleNotFound)?;
    protect(default, members)?;
    check_reference_source(db).await?;
    let used:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM level_tier_references WHERE tier_id IN (SELECT id FROM user_level_tiers WHERE rule_id=?))").bind(id).fetch_one(&mut *db).await?;
    if used {
        return Err(Error::LevelRuleReferenced);
    }
    sqlx::query("DELETE FROM user_level_tiers WHERE rule_id=?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM user_level_rules WHERE id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn enabled(db: &mut SqliteConnection, id: &str) -> Result<()> {
    let (enabled,base)=sqlx::query_as::<_,(bool,bool)>("SELECT enabled,EXISTS(SELECT 1 FROM user_level_tiers WHERE rule_id=r.id AND sort_order=0) FROM user_level_rules r WHERE id=?").bind(id).fetch_optional(db).await?.ok_or(Error::LevelRuleNotFound)?;
    if !enabled {
        Err(Error::LevelRuleDisabled)
    } else if !base {
        Err(Error::LevelData)
    } else {
        Ok(())
    }
}
pub(super) async fn make_default(db: &mut SqliteConnection, id: &str) -> Result<()> {
    enabled(db, id).await?;
    sqlx::query("UPDATE user_level_rules SET is_default=0 WHERE is_default=1 AND id<>?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE user_level_rules SET is_default=1 WHERE id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}
