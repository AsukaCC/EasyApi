use super::{
    AdminCredential, ItemError, ScopedPermission, announcement_id,
    inbox::{ACTIVE, Audience},
    repo,
};
use crate::{
    Store,
    auth::Error,
    usage_history::{ListParams, list_pagination},
    user_directory,
};
use axum::{
    Json,
    extract::{Path, RawQuery, State},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};

pub(super) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    RawQuery(query): RawQuery,
    zone: chrono_tz::Tz,
) -> Result<Json<Value>, ItemError> {
    let params = ListParams::parse(query.as_deref().unwrap_or(""));
    let data = read_page(&store, &actor, &announcement_id(&raw)?, &params, zone).await?;
    Ok(Json(json!({"code":0,"message":"success","data":data})))
}

async fn read_page(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    params: &ListParams<'_>,
    zone: chrono_tz::Tz,
) -> Result<Value, ItemError> {
    let mut tx = store.0.begin().await?;
    actor
        .actor_on(&mut tx, ScopedPermission::AnnouncementRead)
        .await?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let query =
        format!("SELECT notify_mode,targeting,({ACTIVE}) AS active FROM announcements WHERE id=?2");
    let ann = sqlx::query(&query)
        .bind(now)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ItemError::Missing)?;
    let silent = ann.try_get::<String, _>("notify_mode")? == "silent";
    let active = ann.try_get::<bool, _>("active")?;
    let (page, size) = list_pagination(params, 1000);
    let (total, ids) = page_ids(store, &mut tx, params, page, size, zone).await?;
    let rows=sqlx::query("SELECT u.id,u.email,u.username,r.read_at_us FROM json_each(?) p JOIN users u ON u.id=p.value LEFT JOIN announcement_reads r ON r.user_id=u.id AND r.announcement_id=? ORDER BY p.key")
        .bind(json!(ids).to_string()).bind(id).fetch_all(&mut *tx).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let user: String = row.try_get("id")?;
        let audience = Audience::load(&mut tx, user.clone(), now, zone).await?;
        let eligible = silent || (active && audience.visible(&ann)?);
        let mut item = json!({"user_id":user,"email":row.try_get::<String,_>("email")?,"username":row.try_get::<String,_>("username")?,"balance":audience.balance,"available_balance":audience.balance,"level":audience.tier.as_ref().map_or(0,|t|t.1),"eligible":eligible});
        if let Some(us) = row.try_get::<Option<i64>, _>("read_at_us")? {
            item["read_at"] = json!(repo::timestamp(us)?);
        }
        items.push(item);
    }
    tx.commit().await?;
    Ok(
        json!({"items":items,"page":page,"page_size":size,"total":total,"pages":(total/size+i64::from(total%size!=0)).max(1)}),
    )
}

async fn page_ids(
    store: &Store,
    db: &mut SqliteConnection,
    params: &ListParams<'_>,
    page: i64,
    size: i64,
    zone: chrono_tz::Tz,
) -> Result<(i64, Vec<String>), ItemError> {
    let search = params.raw("search").trim();
    let search = search
        .get(..search.len().min(200))
        .ok_or(Error::Unavailable)?;
    let pattern = (!search.is_empty()).then(|| format!("(?i){}", regex::escape(search)));
    let owners = if pattern.is_some() {
        json!(
            crate::personal_keys::owner_matches(db, &store.1, search, false)
                .await
                .map_err(|_| Error::Unavailable)?
        )
        .to_string()
    } else {
        "[]".to_owned()
    };
    let filter=" FROM users u LEFT JOIN wallet_balances w ON w.user_id=u.id LEFT JOIN user_directory_profiles d ON d.user_id=u.id WHERE u.deleted_at IS NULL
        AND (?1 IS NULL OR u.email REGEXP ?1 OR u.username REGEXP ?1 OR d.notes REGEXP ?1 OR u.id IN (SELECT value FROM json_each(?2)))";
    let sort = params
        .get("sort_by")
        .unwrap_or("email")
        .trim()
        .to_ascii_lowercase();
    let asc = params
        .get("sort_order")
        .unwrap_or("asc")
        .trim()
        .eq_ignore_ascii_case("asc");
    let offset = (page - 1) * size;
    if let Some(metric) = user_directory::UsageSort::parse(&sort) {
        let mut ids = sqlx::query_scalar(&format!("SELECT u.id{filter}"))
            .bind(&pattern)
            .bind(&owners)
            .fetch_all(&mut *db)
            .await?;
        let history = user_directory::history_source(db)
            .await
            .map_err(|_| Error::Unavailable)?;
        user_directory::sort_by_usage(db, history, &mut ids, metric, asc, zone)
            .await
            .map_err(|_| Error::Unavailable)?;
        return Ok((
            ids.len() as i64,
            ids.into_iter()
                .skip(offset as usize)
                .take(size as usize)
                .collect(),
        ));
    }
    let total = sqlx::query_scalar(&format!("SELECT count(*){filter}"))
        .bind(&pattern)
        .bind(&owners)
        .fetch_one(&mut *db)
        .await?;
    let last_used;
    let column = match sort.as_str() {
        "email" => "u.email",
        "username" => "u.username",
        "role" => "u.role",
        "concurrency" => "u.concurrency",
        "status" => "u.status",
        "created_at" => "u.created_at COLLATE directory_time",
        "deleted_at" => "u.deleted_at",
        "last_active_at" => "d.last_active_at COLLATE directory_time",
        "balance" => "(w.recharge_balance || ':' || w.bonus_balance) COLLATE directory_wallet",
        "last_used_at" => {
            let history = user_directory::history_source(db)
                .await
                .map_err(|_| Error::Unavailable)?;
            last_used =
                format!("(SELECT max(m.measured_us) FROM {history} m WHERE m.user_id=u.id)");
            &last_used
        }
        _ => "u.id",
    };
    let order = if asc { "ASC" } else { "DESC" };
    let nulls = if asc && sort == "last_used_at" {
        "FIRST"
    } else {
        "LAST"
    };
    let ids=sqlx::query_scalar(&format!("SELECT u.id{filter} ORDER BY {column} {order} NULLS {nulls},u.id {order} LIMIT ?3 OFFSET ?4"))
        .bind(pattern).bind(owners).bind(size).bind(offset).fetch_all(db).await?;
    Ok((total, ids))
}
