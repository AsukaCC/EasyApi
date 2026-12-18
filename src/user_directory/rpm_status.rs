use super::{Error, Result};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(super) async fn read(db: &mut SqliteConnection, owner: &str) -> Result<Value> {
    let (minute, limit, used): (i64, i64, i64) = sqlx::query_as(
        "SELECT unixepoch()/60, u.rpm_limit, coalesce(c.requests,0)
         FROM users u LEFT JOIN gateway_rpm c
           ON c.user_id=u.id AND c.scope='' AND c.minute=unixepoch()/60
         WHERE u.id=? AND u.deleted_at IS NULL",
    )
    .bind(owner)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::NotFound)?;

    let rows: Vec<(String, String, i64, i64, String)> = sqlx::query_as(
        "WITH recent AS (
            SELECT group_id FROM personal_keys WHERE user_id=?1 AND deleted_at IS NULL
            ORDER BY id DESC LIMIT 1000
         ), selected AS (
            SELECT DISTINCT group_id FROM recent WHERE group_id IS NOT NULL AND group_id!=''
         )
         SELECT s.group_id, coalesce(g.name,''), coalesce(c.requests,0),
                coalesce(o.rpm_override,json_extract(g.config,'$.rpm_limit'),0),
                CASE WHEN o.rpm_override IS NOT NULL THEN 'override'
                     WHEN g.id IS NOT NULL THEN 'group' ELSE '' END
         FROM selected s LEFT JOIN groups g ON g.id=s.group_id AND g.deleted_at IS NULL
         LEFT JOIN user_group_overrides o ON o.group_id=s.group_id AND o.user_id=?1
         LEFT JOIN gateway_rpm c ON c.scope=s.group_id AND c.user_id=?1 AND c.minute=?2
         ORDER BY s.group_id",
    )
    .bind(owner)
    .bind(minute)
    .fetch_all(db)
    .await?;
    let groups: Vec<_> = rows.into_iter().map(|(id,name,used,limit,source)| {
        json!({"group_id":id,"group_name":name,"used":used,"limit":limit,"source":source})
    }).collect();
    Ok(json!({"user_rpm_limit":limit,"user_rpm_used":used,
              "per_group":(!groups.is_empty()).then_some(groups)}))
}
