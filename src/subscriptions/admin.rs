use super::*;
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use crate::usage_history::{ListParams, list_pagination};
use axum::extract::{Path, RawQuery};
use sqlx::{QueryBuilder, Row, Sqlite, sqlite::SqliteRow};
use std::collections::BTreeSet;

pub(super) fn canonical(id: &str) -> Option<String> {
    uuid::Uuid::parse_str(id.trim())
        .ok()
        .map(|id| id.to_string())
}

fn filtered<'q>(select: &str, p: &'q ListParams<'_>, us: i64) -> QueryBuilder<'q, Sqlite> {
    let mut q = QueryBuilder::new(select.to_owned());
    q.push(" FROM user_subscriptions s WHERE 1=1");
    for (key, column) in [("user_id", "s.user_id"), ("group_id", "s.group_id")] {
        if let Some(id) = canonical(p.raw(key)) {
            q.push(" AND ").push(column).push("=").push_bind(id);
        }
    }
    if !p.raw("platform").is_empty() {
        q.push(" AND EXISTS(SELECT 1 FROM groups g WHERE g.id=s.group_id AND g.deleted_at IS NULL AND g.platform=").push_bind(p.raw("platform")).push(")");
    }
    let status = p.raw("status");
    if !matches!(status, "" | "revoked") {
        q.push(" AND s.deleted_at IS NULL");
    }
    match status {
        "" => {}
        "revoked" => {
            q.push(" AND s.deleted_at IS NOT NULL");
        }
        "active" => {
            q.push(" AND s.status='active' AND s.expires_at_us>")
                .push_bind(us);
        }
        "expired" => {
            q.push(" AND (s.status='expired' OR (s.status='active' AND s.expires_at_us<=")
                .push_bind(us)
                .push("))");
        }
        other => {
            q.push(" AND s.status=").push_bind(other);
        }
    }
    q
}

async fn read_page(
    db: &mut SqliteConnection,
    raw: &str,
    zone: Tz,
    now: DateTime<Utc>,
    projection: Projection,
) -> Result<Value> {
    let p = ListParams::parse(raw);
    let (page, size) = list_pagination(&p, 1000);
    let us = now.timestamp_micros();
    let total: i64 = filtered("SELECT count(*)", &p, us)
        .build_query_scalar()
        .fetch_one(&mut *db)
        .await?;
    let sort = p.get("sort_by").unwrap_or("created_at");
    let field = match sort {
        "expires_at" => "s.expires_at_us",
        "status" => "s.status",
        _ => "s.created_at_us",
    };
    let mut q = filtered("SELECT s.*", &p, us);
    q.push(" ORDER BY ")
        .push(field)
        .push(if !sort.is_empty() && p.raw("sort_order") == "asc" {
            " ASC"
        } else {
            " DESC"
        })
        .push(",s.id LIMIT ")
        .push_bind(size)
        .push(" OFFSET ")
        .push_bind((page - 1) * size);
    let rows = q.build().fetch_all(&mut *db).await?;
    let items = project(db, rows, zone, now, projection).await?;
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":total/size+i64::from(total%size!=0)}),
    )
}

#[derive(Clone, Copy)]
pub(super) enum Projection {
    IdReceipt,
    RestrictedList,
    RestrictedDetail,
    List,
    GroupList,
    UserList,
    Detail,
    MutationReceipt,
}

impl Projection {
    pub(super) fn receipt(self, mut data: Value) -> Result<Value> {
        match self {
            Self::IdReceipt => Ok(json!({"id":data["id"]})),
            Self::RestrictedDetail | Self::RestrictedList => {
                restrict_fields(&mut data)?;
                Ok(data)
            }
            _ => Ok(data),
        }
    }
}

fn restrict_fields(v: &mut Value) -> Result<()> {
    v.as_object_mut().ok_or(Error::Storage)?.retain(|key, _| {
        matches!(
            key.as_str(),
            "id" | "user_id"
                | "group_id"
                | "starts_at"
                | "expires_at"
                | "status"
                | "daily_window_start"
                | "weekly_window_start"
                | "monthly_window_start"
                | "daily_usage_usd"
                | "weekly_usage_usd"
                | "monthly_usage_usd"
                | "created_at"
                | "updated_at"
                | "revoked_at"
                | "assigned_by"
                | "assigned_at"
                | "notes"
        )
    });
    Ok(())
}

pub(super) struct MutationAccess {
    pub actor: String,
    pub projection: Projection,
    pub key_scope: Option<String>,
}

pub(super) async fn authorize_mutation(
    db: &mut SqliteConnection,
    credential: &AdminCredential,
    permission: ScopedPermission,
) -> Result<MutationAccess> {
    let (actor, projection, key_scope) = match credential {
        AdminCredential::Unrestricted(claims) => (
            Store::admin_on(db, claims).await?.id,
            Projection::MutationReceipt,
            None,
        ),
        AdminCredential::Key(key) => {
            let (owner, policy) = key.verified_policy(db).await?;
            let reader = permission.authorize_policy(&policy)?;
            let projection = if !reader.restricted {
                Projection::MutationReceipt
            } else if ScopedPermission::SubscriptionRead
                .authorize_policy(&policy)
                .is_ok()
            {
                Projection::RestrictedDetail
            } else {
                Projection::IdReceipt
            };
            (owner, projection, Some(key.receipt_scope(&policy)?))
        }
    };
    if !crate::admin_compliance::accepted_on(db, &actor).await? {
        return Err(Error::Rejected(
            StatusCode::LOCKED,
            "ADMIN_COMPLIANCE_ACK_REQUIRED",
            "administrator compliance acknowledgement is required",
        ));
    }
    Ok(MutationAccess {
        actor,
        projection,
        key_scope,
    })
}

async fn project(
    db: &mut SqliteConnection,
    rows: Vec<SqliteRow>,
    zone: Tz,
    now: DateTime<Utc>,
    projection: Projection,
) -> Result<Vec<Value>> {
    let list = matches!(
        projection,
        Projection::List
            | Projection::GroupList
            | Projection::UserList
            | Projection::RestrictedList
    );
    let load_owner = !matches!(projection, Projection::UserList);
    let load_assigner = !matches!(projection, Projection::GroupList | Projection::UserList);
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let restricted = matches!(
        projection,
        Projection::RestrictedList | Projection::RestrictedDetail
    );
    let (users, groups, mut cards) = if restricted {
        Default::default()
    } else {
        let mut people = BTreeSet::new();
        let mut groups = BTreeSet::new();
        let mut ids = vec![];
        for r in &rows {
            ids.push(r.try_get::<&str, _>("id")?);
            groups.insert(r.try_get::<&str, _>("group_id")?);
            if load_owner {
                people.insert(r.try_get::<&str, _>("user_id")?);
            }
            if load_assigner && let Some(actor) = r.try_get::<Option<&str>, _>("assigned_by")? {
                people.insert(actor);
            }
        }
        let users = crate::user_directory::subscription_users(db, &json!(people).to_string())
            .await
            .map_err(|_| Error::Storage)?;
        let groups = crate::groups::subscription_groups(db, &json!(groups).to_string())
            .await
            .map_err(|_| Error::Storage)?;
        // The upstream restore receipt is a bare repository DTO. GETs enrich it with real card counts.
        let cards = match projection {
            Projection::MutationReceipt => Default::default(),
            _ => repo::page_cards(db, &json!(ids).to_string(), now.timestamp_micros()).await?,
        };
        (users, groups, cards)
    };
    let mut result = Vec::with_capacity(rows.len());
    for r in &rows {
        let uid: &str = r.try_get("user_id")?;
        let id: &str = r.try_get("id")?;
        let gid: &str = r.try_get("group_id")?;
        let actor = r.try_get::<Option<&str>, _>("assigned_by")?;
        let revoked = r.try_get::<Option<i64>, _>("deleted_at")?;
        let status = match (revoked, r.try_get::<&str, _>("status")?) {
            (Some(_), _) => "revoked",
            (None, "active")
                if list && r.try_get::<i64, _>("expires_at_us")? <= now.timestamp_micros() =>
            {
                "expired"
            }
            (_, v) => v,
        };
        let mut v = repo::term_dto(
            r,
            uid,
            status,
            cards.remove(id).unwrap_or_default(),
            zone,
            now,
            list,
        )?;
        v["assigned_by"] = json!(actor);
        v["assigned_at"] = json!(
            r.try_get::<Option<i64>, _>("assigned_at_us")?
                .map(stamp)
                .transpose()?
                .as_deref()
                .unwrap_or("0001-01-01T00:00:00Z")
        );
        v["notes"] = json!(r.try_get::<Option<&str>, _>("notes")?.unwrap_or_default());
        if let Some(t) = revoked {
            v["revoked_at"] = json!(stamp(t)?);
        }
        if restricted {
            restrict_fields(&mut v)?;
        }
        if let Some(u) = users.get(uid) {
            v["user"] = u.clone();
        }
        if load_assigner && let Some(a) = actor.and_then(|u| users.get(u)) {
            v["assigned_by_user"] = a.clone();
        }
        if let Some(g) = groups.get(gid) {
            v["group"] = g.clone();
        }
        result.push(v);
    }
    Ok(result)
}

async fn authorized(
    store: &Store,
    credential: &AdminCredential,
    projection: Projection,
) -> Result<(sqlx::Transaction<'static, Sqlite>, Projection)> {
    let mut tx = store.0.begin().await?;
    let (_, reader) = credential
        .access_on(&mut tx, ScopedPermission::SubscriptionRead)
        .await?;
    repo::policy(&mut tx, true, true).await?;
    let projection = if reader.restricted {
        if matches!(projection, Projection::Detail) {
            Projection::RestrictedDetail
        } else {
            Projection::RestrictedList
        }
    } else {
        projection
    };
    Ok((tx, projection))
}

pub(super) async fn page(
    State((store, zone)): State<(Store, Tz)>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>> {
    let (mut tx, projection) = authorized(&store, &credential, Projection::List).await?;
    let now = DateTime::from(std::time::SystemTime::now());
    let data = read_page(&mut tx, raw.as_deref().unwrap_or(""), zone, now, projection).await?;
    tx.commit().await?;
    Ok(ok(data))
}

pub(super) const NOT_FOUND: Error = Error::Rejected(
    StatusCode::NOT_FOUND,
    "SUBSCRIPTION_NOT_FOUND",
    "subscription not found",
);

pub(super) async fn group_page(
    State((store, zone)): State<(Store, Tz)>,
    credential: AdminCredential,
    Path(raw_id): Path<String>,
    RawQuery(raw_query): RawQuery,
) -> Result<Json<Value>> {
    let (mut tx, projection) = authorized(&store, &credential, Projection::GroupList).await?;
    let id = canonical(&raw_id).ok_or(Error::BadRequest("Invalid group ID"))?;
    let params = ListParams::parse(raw_query.as_deref().unwrap_or(""));
    let (page, size) = list_pagination(&params, 1000);
    let data = group_subscriptions(&mut tx, &id, page, size, zone, projection).await?;
    tx.commit().await?;
    Ok(ok(data))
}

pub(super) async fn user_list(
    State((store, zone)): State<(Store, Tz)>,
    credential: AdminCredential,
    Path(raw_id): Path<String>,
) -> Result<Json<Value>> {
    let (mut tx, projection) = authorized(&store, &credential, Projection::UserList).await?;
    let owner = canonical(&raw_id).ok_or(Error::BadRequest("Invalid user ID"))?;
    let items = user_subscriptions(&mut tx, &owner, zone, projection).await?;
    tx.commit().await?;
    Ok(ok(Value::Array(items)))
}

async fn user_subscriptions(
    db: &mut SqliteConnection,
    owner: &str,
    zone: Tz,
    projection: Projection,
) -> Result<Vec<Value>> {
    let rows=sqlx::query("SELECT * FROM user_subscriptions WHERE user_id=? AND deleted_at IS NULL ORDER BY created_at_us DESC,id")
        .bind(owner).fetch_all(&mut *db).await?;
    project(
        db,
        rows,
        zone,
        DateTime::from(std::time::SystemTime::now()),
        projection,
    )
    .await
}

async fn group_subscriptions(
    db: &mut SqliteConnection,
    id: &str,
    page: i64,
    size: i64,
    zone: Tz,
    projection: Projection,
) -> Result<Value> {
    const MEMBERS: &str = "FROM user_subscriptions WHERE group_id=? AND deleted_at IS NULL";
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) {MEMBERS}"))
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    let rows = sqlx::query(&format!(
        "SELECT * {MEMBERS} ORDER BY created_at_us DESC,id LIMIT ? OFFSET ?"
    ))
    .bind(id)
    .bind(size)
    .bind((page - 1) * size)
    .fetch_all(&mut *db)
    .await?;
    let items = project(
        db,
        rows,
        zone,
        DateTime::from(std::time::SystemTime::now()),
        projection,
    )
    .await?;
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":total/size+i64::from(total%size!=0)}),
    )
}

pub(super) async fn read_detail(
    db: &mut SqliteConnection,
    id: &str,
    zone: Tz,
    projection: Projection,
) -> Result<Value> {
    if matches!(projection, Projection::IdReceipt) {
        let saved: String = sqlx::query_scalar(
            "SELECT id FROM user_subscriptions WHERE id=? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(NOT_FOUND)?;
        return Ok(json!({"id":saved}));
    }
    let rows = sqlx::query("SELECT * FROM user_subscriptions WHERE id=? AND deleted_at IS NULL")
        .bind(id)
        .fetch_all(&mut *db)
        .await?;
    project(
        db,
        rows,
        zone,
        DateTime::from(std::time::SystemTime::now()),
        projection,
    )
    .await?
    .pop()
    .ok_or(NOT_FOUND)
}

pub(super) async fn detail(
    State((store, zone)): State<(Store, Tz)>,
    credential: AdminCredential,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    let (mut tx, projection) = authorized(&store, &credential, Projection::Detail).await?;
    let data = read_detail(
        &mut tx,
        &canonical(&id).ok_or(Error::InvalidId)?,
        zone,
        projection,
    )
    .await?;
    tx.commit().await?;
    Ok(ok(data))
}
