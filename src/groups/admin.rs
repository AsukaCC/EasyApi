use super::{Error, Result, admin_config, repo, sort, success};
use crate::{
    Store,
    auth::scoped::{AdminCredential, KeyCredential, ScopedPermission},
    settings::ScopedKeyPolicy,
    usage_history::{ListParams, list_pagination},
};
use axum::{
    extract::{Path, RawQuery, State},
    http::HeaderMap,
    response::Response,
};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
use std::collections::BTreeMap;

pub(super) async fn sort_order(
    State(store): State<Store>,
    credential: AdminCredential,
    body: std::result::Result<axum::Json<sort::Request>, axum::extract::rejection::JsonRejection>,
) -> axum::response::Result<Response> {
    credential
        .actor_on(
            &mut *store.0.acquire().await.map_err(Error::from)?,
            ScopedPermission::FullAccess,
        )
        .await?;
    let request = body.map_err(|_| Error::BadSort)?.0;
    let ranks = request.ranks()?;
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    sort::apply(&mut tx, &ranks).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(success(
        json!({"message":"Sort order updated successfully"}),
    ))
}

pub(super) async fn all(
    State(store): State<Store>,
    RawQuery(raw): RawQuery,
    key: Option<axum::Extension<KeyCredential>>,
    h: HeaderMap,
) -> axum::response::Result<Response> {
    read(store, raw, h, key, true).await
}
pub(super) async fn list(
    State(store): State<Store>,
    RawQuery(raw): RawQuery,
    key: Option<axum::Extension<KeyCredential>>,
    h: HeaderMap,
) -> axum::response::Result<Response> {
    read(store, raw, h, key, false).await
}
async fn read(
    store: Store,
    raw: Option<String>,
    h: HeaderMap,
    key: Option<axum::Extension<KeyCredential>>,
    all: bool,
) -> axum::response::Result<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let policy = group_reader(&mut tx, &store, &h, key, ScopedPermission::GroupDetail).await?;
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let v = match policy.filter(|p| !p.reads_all_groups()) {
        Some(policy) => scoped_catalog(&mut tx, &p, all, &policy).await?,
        None => catalog(&mut tx, &p, all).await?,
    };
    tx.commit().await.map_err(Error::from)?;
    Ok(success(v))
}

pub(super) async fn detail(
    State(store): State<Store>,
    Path(id): Path<String>,
    key: Option<axum::Extension<KeyCredential>>,
    h: HeaderMap,
) -> axum::response::Result<Response> {
    // These fixed static routes are not entity IDs. Keep them unregistered until implemented.
    if id == "usage-summary" {
        return Err(axum::http::StatusCode::NOT_FOUND.into());
    }
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let policy = group_reader(&mut tx, &store, &h, key, ScopedPermission::GroupDetail).await?;
    let id = group_id(&id, policy.is_some())?.to_string();
    let value = match policy {
        Some(policy) => scoped_detail(&mut tx, &id, &policy).await?,
        None => by_id(&mut tx, &id).await?,
    };
    tx.commit().await.map_err(Error::from)?;
    Ok(success(value))
}

pub(super) struct GroupFields(serde_json::Map<String, Value>);

impl<'de> serde::Deserialize<'de> for GroupFields {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> std::result::Result<Self, D::Error> {
        struct Fields;
        impl<'de> serde::de::Visitor<'de> for Fields {
            type Value = GroupFields;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a group request object")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut input: A,
            ) -> std::result::Result<GroupFields, A::Error> {
                let mut fields = serde_json::Map::new();
                while let Some((mut name, value)) = input.next_entry::<String, Value>()? {
                    // Go matches the DTO's JSON tags without regard to ASCII case.
                    // Nested maps contain user-defined model names and tier IDs.
                    name.make_ascii_lowercase();
                    fields.insert(name, value);
                }
                Ok(GroupFields(fields))
            }
        }
        decoder.deserialize_map(Fields)
    }
}

type WriteBody =
    std::result::Result<axum::Json<GroupFields>, axum::extract::rejection::JsonRejection>;

async fn scoped_detail(
    db: &mut SqliteConnection,
    id: &str,
    policy: &ScopedKeyPolicy,
) -> Result<Value> {
    if policy.reads_all_groups() {
        let row: repo::Row = sqlx::query_as(&format!(
            "SELECT {GROUP_FIELDS} FROM managed_groups g WHERE g.id=? AND g.deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Error::GroupNotVisible)?;
        return row.operator_base();
    }
    let row=sqlx::query_as::<_,ScopedRow>("SELECT id,name,platform,status,admin_config->'models_list_config' models FROM managed_groups WHERE id=? AND deleted_at IS NULL").bind(id).fetch_optional(db).await?.ok_or(Error::GroupNotVisible)?;
    let models = row.model_view(policy).ok_or(Error::GroupNotVisible)?;
    row.dto(models)
}

#[derive(sqlx::FromRow)]
struct ScopedRow {
    id: String,
    name: String,
    platform: String,
    status: String,
    models: Option<String>,
}
impl ScopedRow {
    fn model_view(&self, policy: &ScopedKeyPolicy) -> Option<bool> {
        let target = Some((self.id.as_str(), self.platform.as_str()));
        if policy.group_rule("groups.models.read", target) {
            Some(true)
        } else {
            policy
                .group_rule("groups.list.read", target)
                .then_some(false)
        }
    }
    fn dto(self, models: bool) -> Result<Value> {
        let mut view = json!({"id":self.id,"name":self.name,"platform":self.platform});
        if models {
            let config: admin_config::Models =
                serde_json::from_str(self.models.as_deref().ok_or(Error::Data)?)?;
            view["models_list_config"] = json!(config);
        } else {
            view["status"] = self.status.into();
        }
        Ok(view)
    }
}

async fn scoped_catalog(
    db: &mut SqliteConnection,
    p: &ListParams<'_>,
    all: bool,
    policy: &ScopedKeyPolicy,
) -> Result<Value> {
    use futures_util::TryStreamExt;
    let (page, size) = list_pagination(p, 1000);
    let offset = (page - 1) * size;
    let search = p.raw("search").trim();
    let needle = search
        .get(..search.len().min(100))
        .ok_or(Error::Data)?
        .to_lowercase();
    let status = if !all {
        p.raw("status")
    } else if p.raw("include_inactive") == "true" {
        ""
    } else {
        "active"
    };
    let filters = Filters {
        platform: p.raw("platform"),
        status,
        exclusive: None,
        hits: None,
    };
    // The pinned scoped list filters by stored status, but omits it from its SELECT.
    let mut q = QueryBuilder::new(
        "SELECT g.id,g.name,g.platform,'' AS status,g.admin_config->'models_list_config' AS models FROM managed_groups g",
    );
    filters.apply(&mut q);
    q.push(" ORDER BY g.id");
    let mut rows = q.build_query_as::<ScopedRow>().fetch(db);
    let mut total = 0i64;
    let mut items = Vec::new();
    while let Some(row) = rows.try_next().await? {
        let Some(models) = row.model_view(policy) else {
            continue;
        };
        if !needle.is_empty() && !row.name.to_lowercase().contains(&needle) {
            continue;
        }
        if all || (offset..offset + size).contains(&total) {
            items.push(row.dto(models)?);
        }
        total += 1;
    }
    Ok(if all {
        json!(items)
    } else {
        json!({"items":items,"page":page,"page_size":size,"total":total,"pages":(total/size+i64::from(total%size!=0)).max(1)})
    })
}

pub(super) async fn delete(
    State(store): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
) -> axum::response::Result<Response> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let id = uuid::Uuid::parse_str(id.trim())
        .map_err(|_| Error::BadId)?
        .to_string();
    super::delete::archive(&mut tx, &id).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(success(json!({"message":"Group deleted successfully"})))
}

pub(super) async fn duplicate(
    State(store): State<Store>,
    Path(id): Path<String>,
    h: HeaderMap,
    credential: AdminCredential,
) -> axum::response::Result<Response> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let actor = match &credential {
        AdminCredential::Key(key) => {
            let (_, policy) = key.verified_policy(&mut tx).await?;
            ScopedPermission::FullAccess.authorize_policy(&policy)?;
            key.receipt_scope(&policy)?
        }
        AdminCredential::Unrestricted(_) => {
            let id = credential
                .actor_on(&mut tx, ScopedPermission::FullAccess)
                .await?;
            format!("admin:{id}")
        }
    };
    let id = uuid::Uuid::parse_str(id.trim())
        .map_err(|_| Error::BadId)?
        .to_string();
    let invalid = || Error::Policy("IDEMPOTENCY_KEY_INVALID", "idempotency key is invalid");
    let key = h
        .get("idempotency-key")
        .map(|h| h.to_str().map(str::trim).map_err(|_| invalid()))
        .transpose()?
        .unwrap_or("");
    if key.len() > 128 || !key.bytes().all(|b| (33..=126).contains(&b)) {
        return Err(invalid().into());
    }
    let result = super::duplicate::execute(&mut tx, &store, &id, &actor, key).await?;
    tx.commit().await.map_err(Error::from)?;
    let (data, header) = result?;
    let mut res = success(data);
    if let Some(header) = header {
        res.headers_mut()
            .insert(header, axum::http::HeaderValue::from_static("true"));
    }
    Ok(res)
}

pub(super) async fn create(
    State(store): State<Store>,
    credential: AdminCredential,
    body: WriteBody,
) -> axum::response::Result<Response> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let axum::Json(GroupFields(body)) =
        body.map_err(|_| Error::BadUpdate("Invalid request: expected a group object"))?;
    let value = super::update::create(&mut tx, body).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(success(value))
}

pub(super) async fn update(
    State(store): State<Store>,
    Path(id): Path<String>,
    h: HeaderMap,
    key: Option<axum::Extension<KeyCredential>>,
    request: axum::extract::Request,
) -> axum::response::Result<Response> {
    use axum::extract::FromRequest;
    enum Input {
        Restricted(Result<axum::body::Bytes>),
        Full(WriteBody),
    }
    let input = if request
        .extensions()
        .get::<crate::auth::scoped::AdminReader>()
        .is_some_and(|r| r.restricted)
    {
        Input::Restricted(
            axum::body::to_bytes(request.into_body(), 65536)
                .await
                .map_err(|_| Error::BadUpdate("仅支持单独提交 models_list_config")),
        )
    } else {
        Input::Full(axum::Json::from_request(request, &store).await)
    };
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let policy = group_reader(&mut tx, &store, &h, key, ScopedPermission::GroupModelsWrite).await?;
    let id = group_id(&id, policy.is_some())?.to_string();
    let value = match (input, policy) {
        (Input::Restricted(body), Some(policy)) => {
            save_scoped_models(&mut tx, &id, &policy, body).await?
        }
        (Input::Full(body), None) => {
            let axum::Json(GroupFields(body)) = body
                .map_err(|_| Error::BadUpdate("Invalid request: expected a group update object"))?;
            super::update::apply(&mut tx, &id, body).await?
        }
        // A permission change during upload requires a fresh request.
        _ => return Err(crate::auth::Error::KeyPermission.into()),
    };
    tx.commit().await.map_err(Error::from)?;
    Ok(success(value))
}

async fn save_scoped_models(
    db: &mut SqliteConnection,
    id: &str,
    policy: &ScopedKeyPolicy,
    body: Result<axum::body::Bytes>,
) -> Result<Value> {
    let (name, platform): (String, String) = sqlx::query_as(
        "SELECT name,platform FROM managed_groups WHERE id=? AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::GroupNotVisible)?;
    if !policy.group_rule("groups.models.write", Some((id, &platform))) {
        return Err(Error::GroupNotVisible);
    }
    let cfg = super::update::scoped_models(&body?)?;
    let saved=sqlx::query("UPDATE groups SET admin_config=json_set(admin_config,'$.models_list_config',json(?)),updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND json_type(admin_config)='object'").bind(cfg.to_string()).bind(id).execute(&mut *db).await?;
    if saved.rows_affected() != 1 {
        return Err(Error::Data);
    }
    super::repo::record_change(db, id).await?;
    Ok(json!({"id":id,"name":name,"platform":platform,"models_list_config":cfg}))
}

pub(super) async fn models_list_candidates_for_create(
    _: crate::auth::scoped::AdminReader,
    RawQuery(raw): RawQuery,
) -> Response {
    let params = ListParams::parse(raw.as_deref().unwrap_or(""));
    let platform = match params.raw("platform").trim() {
        "" => "openai",
        requested => requested,
    };
    success(json!({"models":super::candidates::defaults(platform)}))
}

pub(super) async fn models_list_candidates(
    State(store): State<Store>,
    Path(id): Path<String>,
    RawQuery(raw): RawQuery,
    key: Option<axum::Extension<KeyCredential>>,
    h: HeaderMap,
) -> axum::response::Result<Response> {
    let mut db = store.0.begin().await.map_err(Error::from)?;
    let policy = group_reader(
        &mut db,
        &store,
        &h,
        key,
        ScopedPermission::GroupModelCandidates,
    )
    .await?;
    let params = ListParams::parse(raw.as_deref().unwrap_or(""));
    let id = group_id(&id, policy.is_some())?;
    let models = super::candidates::list(
        &mut db,
        &store.1,
        id,
        params.raw("platform").trim(),
        params.raw("purpose") == "dynamic_rate",
        policy.as_ref(),
    )
    .await?;
    db.commit().await.map_err(Error::from)?;
    Ok(success(json!({"models": models})))
}

pub(super) async fn group_reader(
    db: &mut SqliteConnection,
    store: &Store,
    h: &HeaderMap,
    key: Option<axum::Extension<KeyCredential>>,
    permission: ScopedPermission,
) -> axum::response::Result<Option<ScopedKeyPolicy>> {
    if let Some(axum::Extension(key)) = key {
        let (owner, raw) = key.verify(db).await?;
        if !crate::auth::scoped::active_creator(db, &owner).await? {
            return Err(crate::auth::Error::InvalidAdminKey.into());
        }
        let policy: ScopedKeyPolicy =
            serde_json::from_str(&raw).map_err(|_| crate::auth::Error::InvalidAdminKey)?;
        permission.authorize_policy(&policy)?;
        Ok((!policy.full_access).then_some(policy))
    } else {
        let claims = store.admin_claims(h)?;
        Store::admin_on(db, &claims).await?;
        Ok(None)
    }
}
fn group_id(id: &str, restricted: bool) -> Result<uuid::Uuid> {
    if restricted && id.trim() != id {
        return Err(Error::BadUpdate("分组 ID 无效"));
    }
    uuid::Uuid::parse_str(id.trim()).map_err(|_| {
        if restricted {
            Error::GroupNotVisible
        } else {
            Error::BadId
        }
    })
}

#[derive(sqlx::FromRow)]
struct Group {
    #[sqlx(flatten)]
    base: repo::Row,
    model_forwarding: Option<String>,
    admin_config: Option<String>,
    sort_order: i64,
}
#[derive(sqlx::FromRow, Default)]
struct Counts {
    account_count: i64,
    active_account_count: i64,
    rate_limited_account_count: i64,
    missing: i64,
}
impl Group {
    fn dto(self, counts: Counts) -> Result<Value> {
        if counts.missing != 0 {
            return Err(Error::Data);
        }
        let cfg: admin_config::Config =
            serde_json::from_str(self.admin_config.as_deref().ok_or(Error::Data)?)?;
        let forwarding: BTreeMap<String, String> =
            serde_json::from_str(self.model_forwarding.as_deref().ok_or(Error::Data)?)?;
        let mut v = self.base.operator_base()?;
        let Value::Object(fields) = serde_json::to_value(cfg)? else {
            return Err(Error::Data);
        };
        v.as_object_mut().ok_or(Error::Data)?.extend(fields);
        v["model_forwarding"] = json!(forwarding);
        v["sort_order"] = json!(self.sort_order);
        for (name, n) in [
            ("account_count", counts.account_count),
            ("active_account_count", counts.active_account_count),
            (
                "rate_limited_account_count",
                counts.rate_limited_account_count,
            ),
        ] {
            if n != 0 {
                v[name] = json!(n);
            }
        }
        Ok(v)
    }
}
#[derive(sqlx::FromRow)]
struct CountedGroup {
    #[sqlx(flatten)]
    group: Group,
    #[sqlx(flatten)]
    counts: Counts,
}
// Live inventory only: archived accounts and unrelated bindings don't contribute.
const MEMBERSHIPS:&str="SELECT b.group_id,d.account_id IS NULL AS missing,
  (d.status='active' AND d.schedulable AND d.fingerprint_cooldown_until_us IS NULL AND (d.expires_at IS NULL OR d.expires_at>unixepoch() OR NOT d.auto_pause)) AS eligible,
  (coalesce(d.rate_limit_reset_at,0)>unixepoch() OR coalesce(d.overload_until,0)>unixepoch() OR coalesce(d.temp_unschedulable_until,0)>unixepoch()) AS cooling
  FROM upstream_account_groups b JOIN upstream_accounts a ON a.id=b.account_id LEFT JOIN upstream_account_data d ON d.account_id=a.id WHERE a.deleted_at IS NULL";
const GROUP_FIELDS: &str = "g.*,NULL AS daily_usage,NULL AS weekly_usage,NULL AS monthly_usage";
const COUNT_FIELDS: &str = "count(*) AS account_count,coalesce(sum(eligible AND NOT cooling),0) AS active_account_count,
  coalesce(sum(eligible AND cooling),0) AS rate_limited_account_count,coalesce(sum(missing),0) AS missing";

pub(super) async fn by_id(db: &mut SqliteConnection, id: &str) -> Result<Value> {
    let group = sqlx::query_as::<_, Group>(&format!(
        "SELECT {GROUP_FIELDS} FROM managed_groups g WHERE g.id=? AND g.deleted_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::GroupNotFound)?;
    // Go's GetByID tolerates failure of loadAccountCounts, not failure of GetByIDLite.
    let counts = sqlx::query_as::<_, Counts>(&format!(
        "SELECT {COUNT_FIELDS} FROM ({MEMBERSHIPS} AND b.group_id=?)"
    ))
    .bind(id)
    .fetch_one(&mut *db)
    .await
    .unwrap_or_default();
    let mut dto = group.dto(counts)?;
    super::routing_ids::resolve(db, std::slice::from_mut(&mut dto)).await?;
    Ok(dto)
}

struct Filters<'a> {
    platform: &'a str,
    status: &'a str,
    exclusive: Option<bool>,
    hits: Option<String>,
}
impl Filters<'_> {
    fn apply<'q>(&'q self, q: &mut QueryBuilder<'q, Sqlite>) {
        q.push(" WHERE g.deleted_at IS NULL");
        for (field, val) in [("g.platform", self.platform), ("g.status", self.status)] {
            if !val.is_empty() {
                q.push(" AND ").push(field).push("=").push_bind(val);
            }
        }
        if let Some(ex) = self.exclusive {
            q.push(" AND g.is_exclusive=").push_bind(ex);
        }
        if let Some(hits) = &self.hits {
            q.push(" AND g.id IN (SELECT value FROM json_each(")
                .push_bind(hits)
                .push("))");
        }
    }
}
async fn catalog(db: &mut SqliteConnection, p: &ListParams<'_>, all: bool) -> Result<Value> {
    let both = all && p.raw("include_inactive") == "true";
    let (page, size) = list_pagination(p, 1000);
    let mut f = Filters {
        platform: if both { "" } else { p.raw("platform") },
        status: if both {
            ""
        } else if all {
            "active"
        } else {
            p.raw("status")
        },
        exclusive: None,
        hits: None,
    };
    if !all {
        if !p.raw("is_exclusive").is_empty() {
            f.exclusive = Some(p.raw("is_exclusive") == "true");
        }
        let raw = p.raw("search").trim();
        if !raw.is_empty() {
            // Fixed Go handler cuts at 100 bytes. A split UTF-8 codepoint isn't valid PG text.
            let needle = raw
                .get(..raw.len().min(100))
                .ok_or(Error::Data)?
                .to_lowercase();
            // SQLite lower() is ASCII-only. Compare just the filtered display text in Rust.
            let hits = {
                let mut search =
                    QueryBuilder::new("SELECT g.id,g.name,g.description FROM managed_groups g");
                f.apply(&mut search);
                use futures_util::TryStreamExt;
                let mut rows = search
                    .build_query_as::<(String, String, String)>()
                    .fetch(&mut *db);
                let mut ids = vec![];
                while let Some((id, n, d)) = rows.try_next().await? {
                    if n.to_lowercase().contains(&needle) || d.to_lowercase().contains(&needle) {
                        ids.push(id);
                    }
                }
                serde_json::to_string(&ids)?
            };
            f.hits = Some(hits);
        }
    }
    let total: i64 = if all {
        0
    } else {
        let mut q = QueryBuilder::new("SELECT count(*) FROM managed_groups g");
        f.apply(&mut q);
        q.build_query_scalar().fetch_one(&mut *db).await?
    };
    let mut q = QueryBuilder::new(format!("WITH memberships AS ({MEMBERSHIPS}), counts AS (SELECT group_id,{COUNT_FIELDS} FROM memberships GROUP BY group_id)
        SELECT {GROUP_FIELDS},coalesce(c.account_count,0) AS account_count,coalesce(c.active_account_count,0) AS active_account_count,
        coalesce(c.rate_limited_account_count,0) AS rate_limited_account_count,coalesce(c.missing,0) AS missing FROM managed_groups g LEFT JOIN counts c ON c.group_id=g.id"));
    f.apply(&mut q);
    let sort = if all {
        "sort_order"
    } else {
        p.get("sort_by").unwrap_or("sort_order")
    }
    .trim()
    .to_ascii_lowercase();
    let order = p
        .get("sort_order")
        .unwrap_or("asc")
        .trim()
        .to_ascii_lowercase();
    let desc = !all
        && !sort.is_empty()
        && (order == "desc" || (sort == "account_count" && order != "asc"));
    let dir = if desc { " DESC" } else { " ASC" };
    let field = match sort.as_str() {
        "id" => "g.id",
        "name" => "g.name",
        "platform" => "g.platform",
        "billing_type" | "subscription_type" => "g.subscription_type",
        "rate_multiplier" => "g.rate_units",
        "is_exclusive" => "g.is_exclusive",
        "status" => "g.status",
        "created_at" => "g.created_at COLLATE directory_time",
        "account_count" => "account_count",
        _ => "g.sort_order",
    };
    q.push(" ORDER BY ").push(field).push(dir);
    if field == "account_count" {
        q.push(",g.sort_order ASC,g.id ASC");
    } else if field != "g.id" {
        q.push(",g.id").push(dir);
    }
    if !all {
        q.push(" LIMIT ")
            .push_bind(size)
            .push(" OFFSET ")
            .push_bind((page - 1) * size);
    } else if both {
        q.push(" LIMIT 1000");
    }
    let mut items = q
        .build_query_as::<CountedGroup>()
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .map(|row| row.group.dto(row.counts))
        .collect::<Result<Vec<_>>>()?;
    super::routing_ids::resolve(db, &mut items).await?;
    Ok(if all {
        json!(items)
    } else {
        json!({"items":items,"page":page,"page_size":size,"total":total,"pages":(total/size+i64::from(total%size!=0)).max(1)})
    })
}
