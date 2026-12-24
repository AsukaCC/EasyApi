use super::Query;
use crate::usage_history::{
    Error, INCOMPLETE, Result,
    record::Record,
    repo::{self, KEY_JOIN, RECORD},
};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
use std::collections::HashMap;

#[derive(sqlx::FromRow)]
struct PickerRow {
    id: String,
    email: String,
    deleted: bool,
    profile_match: bool,
    key_id: Option<String>,
    envelope: Option<Vec<u8>>,
}

pub(super) async fn user_options(
    db: &mut SqliteConnection,
    keys: &crate::auth::keys::Keys,
    admins: bool,
    query: &str,
) -> Result<Value> {
    use futures_util::TryStreamExt;
    if query.is_empty() {
        return Ok(json!([]));
    }
    let term = format!("(?i){}", regex::escape(query));
    let fragment = regex::Regex::new(&term).map_err(|_| Error::Storage)?;
    let mut rows = sqlx::query_as::<_, PickerRow>(
        "WITH candidates AS (
            SELECT u.id,u.email,u.deleted_at IS NOT NULL AS deleted,
                   (u.email REGEXP ?2 OR u.username REGEXP ?2 OR coalesce(d.notes,'') REGEXP ?2) AS profile_match
            FROM users u LEFT JOIN user_directory_profiles d ON d.user_id=u.id
            WHERE NOT ?1 OR u.role='admin'
         )
         SELECT c.*, k.id AS key_id, k.envelope
         FROM candidates c LEFT JOIN personal_keys k
           ON NOT c.profile_match AND k.user_id=c.id AND k.deleted_at IS NULL
         WHERE c.profile_match OR k.id IS NOT NULL
         ORDER BY c.email,c.id",
    )
    .bind(admins)
    .bind(term)
    .fetch(db);
    let mut users = Vec::new();
    let mut last_match = None;
    while let Some(row) = rows.try_next().await? {
        if last_match.as_ref() == Some(&row.id) {
            continue;
        }
        if !row.profile_match {
            let id = row.key_id.as_deref().ok_or(Error::Storage)?;
            let envelope = row.envelope.as_deref().ok_or(Error::Storage)?;
            if !crate::personal_keys::matches_fragment(keys, &row.id, id, envelope, &fragment)
                .map_err(|_| Error::Storage)?
            {
                continue;
            }
        }
        users.push(json!({"id":row.id,"email":row.email,"deleted":row.deleted}));
        last_match = Some(row.id);
        if users.len() == 30 {
            break;
        }
    }
    Ok(Value::Array(users))
}
pub(super) async fn key_options(
    db: &mut SqliteConnection,
    owner: Option<&str>,
    query: &str,
) -> Result<Value> {
    let mut b = QueryBuilder::<Sqlite>::new(
        "SELECT id,name,user_id FROM personal_keys WHERE deleted_at IS NULL",
    );
    if let Some(id) = owner {
        b.push(" AND user_id=").push_bind(id);
    }
    if !query.is_empty() {
        b.push(" AND name REGEXP ")
            .push_bind(format!("(?i){}", regex::escape(query)));
    }
    let rows: Vec<(String, String, String)> = b
        .push(" ORDER BY id DESC LIMIT 30")
        .build_query_as()
        .fetch_all(db)
        .await?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(id, name, user_id)| json!({"id":id,"name":name,"user_id":user_id}))
            .collect(),
    ))
}

pub(super) fn sources(include_archive: bool) -> impl Iterator<Item = bool> {
    std::iter::once(false).chain(include_archive.then_some(true))
}

pub(super) async fn source(db: &mut SqliteConnection) -> Result<bool> {
    let archive = repo::archived(db).await?;
    if archive {
        let verified:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_usage_manifest u JOIN legacy_admin_usage_manifest a USING(singleton,source_id,records)) AND NOT EXISTS(SELECT 1 FROM legacy_usage_history WHERE admin_doc IS NULL)").fetch_one(db).await?;
        if !verified {
            return Err(INCOMPLETE);
        }
    }
    Ok(archive)
}
// Account pickers use local IDs. An archive task keeps the original ID after resolving its source.
pub(super) async fn mapped_archive_account(
    db: &mut SqliteConnection,
    local: &str,
) -> Result<Option<String>> {
    let origin:Option<(bool,String)>=sqlx::query_as("SELECT o.source_id=h.source_id,o.source_account_id FROM account_import_origins o JOIN legacy_usage_manifest h ON h.singleton=1 WHERE o.account_id=?")
        .bind(local).fetch_optional(db).await?;
    match origin {
        Some((true, id)) => Ok(Some(id)),
        Some((false, _)) => Err(INCOMPLETE),
        None => Ok(None),
    }
}
#[derive(sqlx::FromRow)]
pub(super) struct AccountScope {
    pub local_id: Option<String>,
    pub archive_id: Option<String>,
}
impl AccountScope {
    pub(super) async fn lookup(db: &mut SqliteConnection, id: &str, archive: bool) -> Result<Self> {
        if !archive {
            return Ok(Self {
                local_id: Some(id.to_owned()),
                archive_id: None,
            });
        }
        let original = mapped_archive_account(db, id).await?;
        let local: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM upstream_accounts WHERE id=?)")
                .bind(id)
                .fetch_one(&mut *db)
                .await?;
        if local {
            return Ok(Self {
                local_id: Some(id.to_owned()),
                archive_id: original,
            });
        }
        Self::from_original(db, id).await
    }

    pub(super) async fn from_original(db: &mut SqliteConnection, original: &str) -> Result<Self> {
        let local_id = sqlx::query_scalar("SELECT o.account_id FROM account_import_origins o JOIN legacy_usage_manifest h USING(source_id)
                WHERE h.singleton=1 AND o.source_account_id=?").bind(original).fetch_optional(db).await?;
        Ok(Self {
            local_id,
            archive_id: Some(original.to_owned()),
        })
    }

    pub(super) fn filter(&self, b: &mut QueryBuilder<'_, Sqlite>) {
        b.push(" AND ((m.archived=0 AND m.account_id=")
            .push_bind(self.local_id.clone())
            .push(") OR (m.archived=1 AND m.account_id=")
            .push_bind(self.archive_id.clone())
            .push("))");
    }
}

pub(super) async fn bind_source(db: &mut SqliteConnection, q: &mut Query) -> Result<()> {
    q.f.archive = source(db).await?;
    if let Some(id) = &q.account {
        q.account_scope = Some(AccountScope::lookup(db, id, q.f.archive).await?);
    }
    Ok(())
}
pub(super) async fn check(db: &mut SqliteConnection, q: &mut Query) -> Result<()> {
    bind_source(db, q).await?;
    if scoped(QueryBuilder::new("SELECT 1"), "", q, true, false)
        .push(" LIMIT 1")
        .build()
        .fetch_optional(db)
        .await?
        .is_some()
    {
        return Err(INCOMPLETE);
    }
    Ok(())
}

pub(super) fn scoped<'a>(
    mut b: QueryBuilder<'a, Sqlite>,
    joins: &str,
    q: &'a Query,
    missing: bool,
    filter_mismatch: bool,
) -> QueryBuilder<'a, Sqlite> {
    b.push(" FROM admin_request_rows m LEFT JOIN users u ON m.system_test=0 AND u.id=m.user_id ")
        .push(joins)
        .push(" WHERE (m.system_test=1 OR u.id IS NOT NULL) AND m.archived<=")
        .push_bind(q.f.archive);
    match q.role {
        "system" => {
            b.push(" AND m.system_test=1");
        }
        "regular" => {
            b.push(" AND u.role<>'admin'");
        }
        "admin" => {
            b.push(" AND u.role='admin'");
        }
        _ => {}
    }
    if let Some(owner) = &q.owner {
        b.push(" AND m.user_id=").push_bind(owner);
    }
    if let Some(scope) = &q.account_scope {
        scope.filter(&mut b);
    }
    if let Some(id) = &q.request {
        b.push(" AND m.request_id=").push_bind(id);
    }
    if filter_mismatch && let Some(x) = q.mismatch {
        b.push(" AND m.mismatch=").push_bind(x);
    }
    repo::filter_rows(&mut b, &q.f, missing);
    b
}
#[derive(sqlx::FromRow)]
struct NativeRow {
    channel_mapped_model: Option<String>,
    channel_id: Option<String>,
    #[sqlx(flatten)]
    row: Record,
    email: String,
    username: String,
    role: String,
    deleted_at: Option<String>,
    name: Option<String>,
    model: String,
    response_model: Option<String>,
    response_model_mismatch: Option<bool>,
    upstream_endpoint: Option<String>,
    upstream_request_id: Option<String>,
    account_rate_e4: i64,
}
fn user(v: &mut Value, email: String, username: String, role: String, deleted: Option<String>) {
    v["user"] = json!({"id":v["user_id"],"email":email,"username":username,"role":role});
    if let Some(time) = deleted {
        v["user"]["deleted_at"] = json!(time);
    }
}
impl NativeRow {
    fn dto(self, restricted: bool) -> Result<Value> {
        let mut v = self.row.dto(!restricted)?;
        if let Some(channel) = self.channel_id {
            v["channel_id"] = channel.into();
        }
        if let Some(raw) = &self.row.account_stats_cost {
            v["account_stats_cost"] =
                crate::groups::point_number(repo::cost_e10(raw, true)?, 10).into();
        }

        if !restricted {
            user(
                &mut v,
                self.email,
                self.username,
                self.role,
                self.deleted_at,
            );
        }
        if let Some(requested) = v["model"].as_str() {
            let chain = match self.channel_mapped_model.as_deref() {
                Some(mapped) if mapped != self.model => {
                    Some(format!("{requested}→{mapped}→{}", self.model))
                }
                Some(mapped) => Some(format!("{requested}→{mapped}")),
                None if requested != self.model => Some(format!("{requested}→{}", self.model)),
                None => None,
            };
            if let Some(chain) = chain {
                v["model_mapping_chain"] = chain.into();
            }
        }
        if self.model != v["model"] {
            v["upstream_model"] = json!(self.model);
        }
        if let Some(response) = self.response_model {
            v["upstream_model_mismatch"] = json!(
                self.response_model_mismatch
                    .unwrap_or_else(|| !self.model.eq_ignore_ascii_case(&response))
            );
            v["upstream_response_model"] = json!(response);
        }
        if let Some(id) = self.upstream_request_id {
            v["upstream_request_id"] = json!(id);
        }
        if let Some(endpoint) = self.upstream_endpoint {
            v["upstream_endpoint"] = endpoint.into();
        }
        v["account_rate_multiplier"] =
            json!(crate::groups::account_rate_number(self.account_rate_e4));
        if !restricted && let Some(name) = self.name {
            v["account"] = json!({"id":v["account_id"],"name":name});
        }
        Ok(v)
    }
}
#[derive(sqlx::FromRow)]
struct LegacyRow {
    record_id: String,
    doc: String,
    admin_doc: String,
    upstream_model: Option<String>,
    key_name: Option<String>,
    email: String,
    username: String,
    role: String,
    deleted_at: Option<String>,
}
impl LegacyRow {
    fn dto(self, restricted: bool) -> Result<Value> {
        let mut v: Value = serde_json::from_str(&self.doc).map_err(|_| Error::Storage)?;
        let mut meta: serde_json::Map<String, Value> =
            serde_json::from_str(&self.admin_doc).map_err(|_| Error::Storage)?;
        let obj = v.as_object_mut().ok_or(Error::Storage)?;
        for k in [
            "billing_tier",
            "channel_id",
            "model_mapping_chain",
            "upstream_response_model",
            "upstream_request_id",
            "upstream_endpoint",
            "upstream_model_mismatch",
            "account_stats_cost",
            "account_rate_multiplier",
        ] {
            if let Some(x) = meta.remove(k) {
                if x.is_object() || x.is_array() {
                    return Err(Error::Storage);
                }
                obj.insert(k.to_string(), x);
            }
        }
        if !restricted && let Some(a) = meta.get("account") {
            let id = a["id"].as_str().ok_or(Error::Storage)?;
            if obj.get("account_id").and_then(Value::as_str) != Some(id) {
                return Err(Error::Storage);
            }
            obj.insert(
                "account".into(),
                json!({"id":id,"name":a["name"].as_str().ok_or(Error::Storage)?}),
            );
        }
        if let Some(model) = self.upstream_model {
            v["upstream_model"] = json!(model);
        }
        if !restricted && let Some(name) = self.key_name {
            v["api_key"] = json!({"id":v["api_key_id"],"user_id":v["user_id"],"name":name});
        }
        if !restricted {
            user(
                &mut v,
                self.email,
                self.username,
                self.role,
                self.deleted_at,
            );
        }
        Ok(v)
    }
}
fn scoped_record(record: &mut Value) -> Result<()> {
    let fields = record.as_object_mut().ok_or(Error::Storage)?;
    let mut flat = serde_json::Map::new();
    for key in [
        "id",
        "system_test",
        "test_purpose",
        "test_outcome",
        "user_id",
        "api_key_id",
        "account_id",
        "request_id",
        "model",
        "service_tier",
        "requested_service_tier",
        "upstream_response_service_tier",
        "reasoning_effort",
        "inbound_endpoint",
        "upstream_endpoint",
        "group_id",
        "subscription_id",
        "input_tokens",
        "output_tokens",
        "cache_creation_tokens",
        "cache_read_tokens",
        "cache_creation_5m_tokens",
        "cache_creation_1h_tokens",
        "input_cost",
        "output_cost",
        "cache_creation_cost",
        "cache_read_cost",
        "total_cost",
        "actual_cost",
        "rate_multiplier",
        "long_context_billing_applied",
        "billing_type",
        "request_type",
        "stream",
        "openai_ws_mode",
        "native_compaction_v2",
        "duration_ms",
        "first_token_ms",
        "image_count",
        "image_size",
        "image_input_size",
        "image_output_size",
        "image_input_tokens",
        "image_input_cost",
        "image_output_tokens",
        "image_output_cost",
        "image_size_source",
        "image_size_breakdown",
        "media_type",
        "user_agent",
        "ip_address",
        "session_id",
        "cache_ttl_overridden",
        "billing_mode",
        "created_at",
        "upstream_model",
        "upstream_response_model",
        "upstream_model_mismatch",
        "channel_id",
        "model_mapping_chain",
        "upstream_request_id",
        "billing_tier",
        "account_rate_multiplier",
        "account_stats_cost",
    ] {
        flat.insert(key.to_owned(), fields.remove(key).unwrap_or(Value::Null));
    }
    flat.insert("upstream_reasoning_effort".into(), Value::Null);
    *fields = flat;
    Ok(())
}

pub(super) async fn list(
    db: &mut SqliteConnection,
    q: &Query,
    restricted: bool,
    lang: &str,
) -> Result<Value> {
    let f = &q.f;
    let cutoff = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .timestamp_micros()
        - 7 * 86_400_000_000;
    fn visible(
        mut b: QueryBuilder<'_, Sqlite>,
        archive: bool,
        cutoff: i64,
    ) -> QueryBuilder<'_, Sqlite> {
        if archive {
            b.push(" AND (m.hide_old_test=0 OR m.measured_us>")
                .push_bind(cutoff)
                .push(")");
        }
        b
    }
    let exact = q.exact || q.owner.is_some() || f.key.is_some() || q.account.is_some();
    let counted = if exact {
        Some(
            visible(
                scoped(QueryBuilder::new("SELECT count(*)"), "", q, false, true),
                f.archive,
                cutoff,
            )
            .build_query_scalar::<i64>()
            .fetch_one(&mut *db)
            .await?,
        )
    } else {
        None
    };
    let offset = (f.page - 1) * f.size;
    let dir = if f.ascending { " ASC" } else { " DESC" };
    let mut page: Vec<(String, bool, bool)> = visible(
        scoped(
            QueryBuilder::new("SELECT m.id,m.archived,m.system_test"),
            "",
            q,
            false,
            true,
        ),
        f.archive,
        cutoff,
    )
    .push(" ORDER BY ")
    .push(f.order)
    .push(dir)
    .push(",m.id")
    .push(dir)
    .push(" LIMIT ")
    .push_bind(f.size + 1)
    .push(" OFFSET ")
    .push_bind(offset)
    .build_query_as()
    .fetch_all(&mut *db)
    .await?;
    let total = counted.unwrap_or_else(|| offset.saturating_add(page.len() as i64));
    page.truncate(f.size as usize);
    let mut records = HashMap::with_capacity(page.len());
    let tests: Vec<_> = page
        .iter()
        .filter(|(_, _, system)| *system)
        .map(|(id, _, _)| id.as_str())
        .collect();
    super::system::append(db, &tests, restricted, &mut records).await?;
    for archive in sources(f.archive) {
        let ids: Vec<_> = page
            .iter()
            .filter(|(_, a, system)| !*system && *a == archive)
            .map(|(id, _, _)| id)
            .collect();
        if ids.is_empty() {
            continue;
        }
        let mut select = QueryBuilder::new(if archive {
            "SELECT m.id AS record_id,m.doc,m.admin_doc,m.upstream_model,k.name AS key_name"
        } else {
            RECORD
        });
        select.push(",u.email,u.username,u.role,u.deleted_at");
        if !archive {
            select.push(",a.name,m.channel_id,m.channel_mapped_model,coalesce(m.fingerprint_upstream_model,m.bedrock_upstream_model,m.vertex_upstream_model,m.model) AS model,m.response_model,m.response_model_mismatch,m.upstream_request_id,m.upstream_endpoint");
        }
        select
            .push(" FROM ")
            .push(repo::table(archive))
            .push(" m JOIN users u ON u.id=m.user_id")
            .push(KEY_JOIN);
        if !archive {
            select.push(
                " LEFT JOIN upstream_accounts a ON a.id=m.account_id AND a.deleted_at IS NULL",
            );
        }
        select
            .push(" WHERE m.id IN (SELECT value FROM json_each(")
            .push_bind(json!(ids).to_string())
            .push("))");
        if archive {
            for row in select
                .build_query_as::<LegacyRow>()
                .fetch_all(&mut *db)
                .await?
            {
                records.insert(row.record_id.clone(), row.dto(restricted)?);
            }
        } else {
            for row in select
                .build_query_as::<NativeRow>()
                .fetch_all(&mut *db)
                .await?
            {
                records.insert(row.row.id.clone(), row.dto(restricted)?);
            }
        }
    }
    let mut items = page
        .into_iter()
        .map(|(id, _, _)| records.remove(&id).ok_or(Error::Storage))
        .collect::<Result<Vec<_>>>()?;
    let mut groups = HashMap::new();
    for v in &mut items {
        if restricted {
            scoped_record(v)?;
            continue;
        }
        if let Some(id) = v["group_id"].as_str() {
            if !groups.contains_key(id) {
                groups.insert(
                    id.to_owned(),
                    crate::groups::key_group(db, id, lang)
                        .await
                        .map_err(|_| Error::Storage)?,
                );
            }
            if let Some(Some(group)) = groups.get(id) {
                v["group"] = group.clone();
            }
        }
    }
    Ok(
        json!({"items":items,"total":total,"page":f.page,"page_size":f.size,"pages":(total/f.size+i64::from(total%f.size!=0)).max(1)}),
    )
}
