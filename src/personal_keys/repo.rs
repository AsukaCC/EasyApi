use super::{
    Error, INVALID, MISSING, Result, crypto,
    dto::{Changes, Create, Filters, Policy},
    meters::Meters,
};
use crate::Store;
use chrono::{DateTime, Days, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{Sqlite, SqliteConnection, Transaction};
use std::time::SystemTime;
type Tx<'a> = Transaction<'a, Sqlite>;

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    user_id: String,
    name: String,
    group_id: Option<String>,
    ordered_groups: Option<String>,
    status: String,
    envelope: Vec<u8>,
    policy: String,
    expires_at: Option<String>,
    last_used_at: Option<String>,
    created_at: String,
    updated_at: String,
    #[sqlx(flatten)]
    meters: Meters,
}
impl Row {
    fn secret(&self, s: &Store) -> Result<String> {
        crypto::unwrap(&s.1, &self.user_id, &self.id, &self.envelope)
    }
    async fn display(
        self,
        s: &Store,
        conn: &mut SqliteConnection,
        lang: Option<&str>,
    ) -> Result<Value> {
        let key = self.secret(s)?;
        let mut v = json!({"id":self.id,"user_id":self.user_id,"key":key,"name":self.name,"group_id":self.group_id,"group_ids":self.group_id.as_ref().map(|g|[g]),"status":self.status,"created_at":self.created_at,"updated_at":self.updated_at,"expires_at":self.expires_at,"current_concurrency":0,"last_used_at":self.last_used_at,"last_used_ip":null});
        self.meters.write_dto(&mut v, SystemTime::now().into())?;
        if let Some(raw) = self.ordered_groups {
            let groups: Vec<String> = serde_json::from_str(&raw)?;
            if !groups.is_empty() {
                v["group_ids"] = json!(groups);
            }
        }
        let policy: super::dto::Policy = serde_json::from_str(&self.policy)?;
        v.as_object_mut()
            .unwrap()
            .extend(policy.value().as_object().unwrap().clone());
        if let (Some(id), Some(lang)) = (self.group_id, lang)
            && let Some(group) = crate::groups::key_group(conn, &id, lang)
                .await
                .map_err(|_| Error::Storage)?
        {
            v["group"] = group;
        }
        Ok(v)
    }
}
pub(super) async fn read(
    s: &Store,
    conn: &mut SqliteConnection,
    owner: &str,
    id: &str,
    lang: Option<&str>,
) -> Result<Value> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT * FROM personal_keys WHERE id=? AND user_id=? AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(&mut *conn)
    .await?;
    match row {
        Some(r) => r.display(s, conn, lang).await,
        None => {
            if sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM personal_keys WHERE id=? AND deleted_at IS NULL)",
            )
            .bind(id)
            .fetch_one(conn)
            .await?
            {
                Err(Error::Contract(404, "", "API key not found"))
            } else {
                Err(MISSING)
            }
        }
    }
}
async fn may_bind(conn: &mut SqliteConnection, owner: &str, id: &str, now: i64) -> Result<()> {
    // Upstream direct binding looks up a non-archived group by ID; only the chooser filters status.
    let ok:Option<bool>=sqlx::query_scalar("SELECT CASE WHEN subscription_type='subscription' THEN EXISTS(SELECT 1 FROM user_subscriptions WHERE user_id=?1 AND group_id=g.id AND deleted_at IS NULL AND status='active' AND expires_at_us>?3) ELSE NOT is_exclusive OR EXISTS(SELECT 1 FROM user_allowed_groups WHERE user_id=?1 AND group_id=g.id) END FROM managed_groups g WHERE g.id=?2 AND deleted_at IS NULL").bind(owner).bind(id).bind(now).fetch_optional(conn).await?;
    match ok {
        Some(true) => Ok(()),
        Some(false) => Err(Error::Contract(
            403,
            "GROUP_NOT_ALLOWED",
            "user is not allowed to bind this group",
        )),
        None => Err(Error::Contract(404, "GROUP_NOT_FOUND", "group not found")),
    }
}
pub(super) async fn create(
    s: &Store,
    mut tx: Tx<'_>,
    owner: &str,
    r: Create,
    token: Option<&str>,
) -> Result<(Value, bool)> {
    let now: DateTime<Utc> = SystemTime::now().into();
    let at = now.to_rfc3339_opts(SecondsFormat::Micros, true);
    let token = token.map(|k| crypto::digest(&s.1, b"create-token", k.as_bytes()));
    let payload = crypto::digest(&s.1, b"create-payload", &serde_json::to_vec(&r)?);
    if let Some(g) = &r.group_id {
        may_bind(&mut tx, owner, g, now.timestamp_micros()).await?;
    }
    if let Some(t) = &token {
        sqlx::query("DELETE FROM key_create_receipts WHERE expires<=unixepoch()")
            .execute(&mut *tx)
            .await?;
        let old: Option<(Vec<u8>, String,Option<String>)> = sqlx::query_as(
            "SELECT payload_hash,key_id,original_fields FROM key_create_receipts WHERE user_id=? AND token_hash=?",
        )
        .bind(owner)
        .bind(t)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((hash, id, fields)) = old {
            if hash != payload {
                return Err(Error::Contract(
                    409,
                    "IDEMPOTENCY_KEY_CONFLICT",
                    "idempotency key reused with different payload",
                ));
            }
            let mut data = read(s, &mut tx, owner, &id, None).await?;
            if let Some(raw) = fields {
                let mut original: serde_json::Map<String, Value> = serde_json::from_str(&raw)?;
                original.insert("key".into(), data["key"].take());
                data = Value::Object(original);
            }
            return Ok((data, true));
        }
    }
    let expires = r
        .expires_in_days
        .map(|days| {
            now.checked_add_days(Days::new(days.into()))
                .filter(|t| t.timestamp() <= 253402300799)
                .map(|t| t.to_rfc3339_opts(SecondsFormat::Micros, true))
                .ok_or(INVALID)
        })
        .transpose()?;
    sqlx::query("INSERT INTO key_create_limits(user_id) VALUES(?) ON CONFLICT DO NOTHING")
        .bind(owner)
        .execute(&mut *tx)
        .await?;
    let key = match r.custom_key.filter(|k| !k.is_empty()) {
        Some(key) => {
            if sqlx::query_scalar::<_,bool>("SELECT collisions>=20 AND collision_until>unixepoch() FROM key_create_limits WHERE user_id=?").bind(owner).fetch_one(&mut *tx).await?{return Err(Error::Contract(429,"API_KEY_RATE_LIMITED","too many failed attempts, please try again later"));}
            if key.len() < 16 {
                return Err(Error::Contract(
                    400,
                    "API_KEY_TOO_SHORT",
                    "api key must be at least 16 characters",
                ));
            }
            if !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            {
                return Err(Error::Contract(
                    400,
                    "API_KEY_INVALID_CHARS",
                    "api key can only contain letters, numbers, underscores, and hyphens",
                ));
            }
            if key.len() > 128 {
                return Err(INVALID);
            }
            if sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM personal_keys WHERE lookup=?)",
            )
            .bind(crypto::digest(&s.1, b"credential", key.as_bytes()))
            .fetch_one(&mut *tx)
            .await?
            {
                sqlx::query("UPDATE key_create_limits SET collisions=CASE WHEN collision_until>unixepoch() THEN collisions+1 ELSE 1 END, collision_until=unixepoch()+86400 WHERE user_id=?").bind(owner).execute(&mut *tx).await?;
                tx.commit().await?;
                return Err(Error::Contract(
                    409,
                    "API_KEY_EXISTS",
                    "api key already exists",
                ));
            }
            key
        }
        None => {
            let mut bytes = [0; 32];
            getrandom::fill(&mut bytes).map_err(|_| Error::Storage)?;
            format!("sk-{}", hex::encode(bytes))
        }
    };
    if sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM personal_keys WHERE user_id=? AND deleted_at IS NULL",
    )
    .bind(owner)
    .fetch_one(&mut *tx)
    .await?
        >= 200
    {
        return Err(Error::Contract(
            403,
            "API_KEY_COUNT_EXCEEDED",
            "api key count limit reached, please delete unused keys first",
        ));
    }
    let count:i64=sqlx::query_scalar("UPDATE key_create_limits SET creates=CASE WHEN create_until>unixepoch() THEN creates+1 ELSE 1 END,create_until=CASE WHEN create_until>unixepoch() THEN create_until ELSE unixepoch()+3600 END WHERE user_id=? RETURNING creates").bind(owner).fetch_one(&mut *tx).await?;
    if count > 60 {
        tx.commit().await?;
        return Err(Error::Contract(
            429,
            "API_KEY_CREATE_RATE_LIMITED",
            "too many api keys created recently, please try again later",
        ));
    }
    let id = uuid::Uuid::now_v7().to_string();
    let ordered = r.group_id.as_ref().map(|id| json!([id]).to_string());
    sqlx::query("INSERT INTO personal_keys(id,user_id,group_id,name,lookup,envelope,policy,expires_at,created_at,updated_at,ordered_groups) VALUES(?,?,?,?,?,?,?,?,?,?,?)").bind(&id).bind(owner).bind(r.group_id).bind(r.name).bind(crypto::digest(&s.1,b"credential",key.as_bytes())).bind(crypto::wrap(&s.1,owner,&id,&key)?).bind(r.policy.value().to_string()).bind(expires).bind(&at).bind(&at).bind(ordered).execute(&mut *tx).await?;
    let out = read(s, &mut tx, owner, &id, None).await?;
    if let Some(t) = token {
        sqlx::query("INSERT INTO key_create_receipts(user_id,token_hash,payload_hash,key_id,expires,original_fields) VALUES(?,?,?,?,unixepoch()+86400,?)")
            .bind(owner)
            .bind(t)
            .bind(payload)
            .bind(&id)
            .bind(fields_without_key(&out)?)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok((out, false))
}
fn fields_without_key(data: &Value) -> Result<String> {
    let mut fields = data.as_object().ok_or(Error::Storage)?.clone();
    fields.remove("key");
    Ok(serde_json::to_string(&fields)?)
}

pub(super) async fn update(
    s: &Store,
    conn: &mut SqliteConnection,
    owner: &str,
    id: &str,
    c: Changes,
) -> Result<()> {
    let row: Row = sqlx::query_as("SELECT * FROM personal_keys WHERE id=? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(MISSING)?;
    if row.user_id != owner {
        return Err(Error::Contract(
            403,
            "INSUFFICIENT_PERMISSIONS",
            "insufficient permissions",
        ));
    }
    c.policy.validate_ips()?;
    let now: DateTime<Utc> = SystemTime::now().into();
    if let Some(Some(g)) = &c.group {
        may_bind(conn, owner, g, now.timestamp_micros()).await?;
    }
    let explicit_status = c.status.is_some();
    let mut status = c.status.unwrap_or_else(|| row.status.clone());
    if status == "quota_exhausted"
        && (c.reset_quota
            || match &c.policy.quota {
                None => false,
                Some(n) => {
                    let limit = crate::groups::key_limit_units(n.as_str()).ok_or(INVALID)?;
                    limit == 0
                        || limit
                            > crate::groups::key_limit_units(&row.meters.quota_used)
                                .ok_or(Error::Storage)?
                }
            })
    {
        status = "active".to_owned();
    }
    if status == "expired" && c.expires.is_some_and(|e| e.is_none_or(|t| t > now)) {
        status = "active".to_owned();
    }
    let write_status = explicit_status || row.status != status;
    let write_policy = c.policy != Policy::default();
    if !(c.name.is_some()
        || c.group.is_some()
        || c.expires.is_some()
        || write_status
        || write_policy
        || c.reset_quota
        || c.reset_windows)
    {
        return Ok(());
    }

    freeze_receipts(s, conn, owner, id).await?;
    let mut q = sqlx::QueryBuilder::new("UPDATE personal_keys SET ");
    let mut fields = q.separated(", ");
    fields
        .push("updated_at=")
        .push_bind_unseparated(now.to_rfc3339_opts(SecondsFormat::Micros, true));
    if let Some(n) = c.name {
        fields.push("name=").push_bind_unseparated(n);
    }
    if let Some(g) = c.group {
        fields
            .push("ordered_groups=")
            .push_bind_unseparated(g.as_ref().map(|id| json!([id]).to_string()));
        fields.push("group_id=").push_bind_unseparated(g);
    }
    if let Some(e) = c.expires {
        fields
            .push("expires_at=")
            .push_bind_unseparated(e.map(|d| d.to_rfc3339_opts(SecondsFormat::Micros, true)));
    }
    if write_status {
        fields.push("status=").push_bind_unseparated(status);
    }
    if write_policy {
        let mut policy: Policy = serde_json::from_str(&row.policy)?;
        policy.patch(c.policy);
        fields
            .push("policy=")
            .push_bind_unseparated(serde_json::to_string(&policy)?);
    }
    if c.reset_quota {
        fields.push("quota_used='0'");
    }
    if c.reset_windows {
        fields.push("usage_5h='0',usage_1d='0',usage_7d='0',window_5h_us=NULL,window_1d_us=NULL,window_7d_us=NULL");
    }
    q.push(" WHERE deleted_at IS NULL AND user_id=")
        .push_bind(owner)
        .push(" AND id=")
        .push_bind(id);
    if q.build().execute(&mut *conn).await?.rows_affected() != 1 {
        return Err(MISSING);
    }
    if explicit_status {
        sqlx::query("UPDATE key_create_limits SET collisions=0,collision_until=0 WHERE user_id=?")
            .bind(owner)
            .execute(conn)
            .await?;
    }
    Ok(())
}
pub(super) async fn remove(conn: &mut SqliteConnection, owner: &str, id: &str) -> Result<()> {
    let result=sqlx::query("UPDATE personal_keys SET lookup=NULL,envelope=NULL,deleted_at=CURRENT_TIMESTAMP,updated_at=CURRENT_TIMESTAMP WHERE id=? AND user_id=? AND deleted_at IS NULL").bind(id).bind(owner).execute(&mut *conn).await?;
    if result.rows_affected() == 0 {
        return match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM personal_keys WHERE id=? AND deleted_at IS NULL)",
        )
        .bind(id)
        .fetch_one(conn)
        .await?
        {
            true => Err(Error::Contract(
                403,
                "INSUFFICIENT_PERMISSIONS",
                "insufficient permissions",
            )),
            false => Err(MISSING),
        };
    }
    sqlx::query("UPDATE key_create_limits SET collisions=0,collision_until=0 WHERE user_id=?")
        .bind(owner)
        .execute(conn)
        .await?;
    Ok(())
}
pub(super) async fn freeze_receipts(
    s: &Store,
    conn: &mut SqliteConnection,
    owner: &str,
    id: &str,
) -> Result<()> {
    // Receipts created by v10 lack a frozen response. Capture it before mutating the key.
    if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM key_create_receipts WHERE key_id=? AND original_fields IS NULL AND expires>unixepoch())").bind(id).fetch_one(&mut *conn).await? {
        let data=read(s,conn,owner,id,None).await?;
        sqlx::query("UPDATE key_create_receipts SET original_fields=? WHERE key_id=? AND original_fields IS NULL").bind(fields_without_key(&data)?).bind(id).execute(&mut *conn).await?;
    }
    Ok(())
}

pub(super) async fn replace_user_group(
    store: &Store,
    db: &mut SqliteConnection,
    owner: &str,
    old: &str,
    new: &str,
) -> Result<u64> {
    let (status, exclusive, kind): (String, bool, String) = sqlx::query_as(
        "SELECT status,is_exclusive,subscription_type FROM managed_groups WHERE id=? AND deleted_at IS NULL"
    ).bind(new).fetch_optional(&mut *db).await?
        .ok_or(Error::Contract(404, "GROUP_NOT_FOUND", "group not found"))?;
    if status != "active" {
        return Err(Error::Contract(
            400,
            "GROUP_NOT_ACTIVE",
            "target group is not active",
        ));
    }
    if !exclusive {
        return Err(Error::Contract(
            400,
            "GROUP_NOT_EXCLUSIVE",
            "target group is not exclusive",
        ));
    }
    if kind == "subscription" {
        return Err(Error::Contract(
            400,
            "GROUP_IS_SUBSCRIPTION",
            "subscription groups are not supported for replacement",
        ));
    }
    let receipts: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT k.id FROM key_create_receipts r JOIN personal_keys k ON k.id=r.key_id
         WHERE r.original_fields IS NULL AND r.expires>unixepoch() AND k.user_id=?1 AND k.deleted_at IS NULL
         AND (k.group_id=?2 OR EXISTS(SELECT 1 FROM json_each(k.ordered_groups) WHERE value=?2))"
    ).bind(owner).bind(old).fetch_all(&mut *db).await?;
    for key in receipts {
        freeze_receipts(store, db, owner, &key).await?;
    }
    sqlx::query("INSERT INTO user_allowed_groups(user_id,group_id) VALUES(?,?) ON CONFLICT(user_id,group_id) DO NOTHING")
        .bind(owner).bind(new).execute(&mut *db).await?;
    let changed = sqlx::query(
        "UPDATE personal_keys SET group_id=CASE WHEN group_id=?2 THEN ?3 ELSE group_id END,
         ordered_groups=(SELECT json_group_array(CASE WHEN value=?2 THEN ?3 ELSE value END ORDER BY key)
                         FROM json_each(personal_keys.ordered_groups)),
         updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE user_id=?1 AND deleted_at IS NULL
         AND (group_id=?2 OR EXISTS(SELECT 1 FROM json_each(ordered_groups) WHERE value=?2))"
    ).bind(owner).bind(old).bind(new).execute(&mut *db).await?.rows_affected();
    sqlx::query("DELETE FROM user_allowed_groups WHERE user_id=? AND group_id=?")
        .bind(owner)
        .bind(old)
        .execute(db)
        .await?;
    Ok(changed)
}

pub(super) async fn group_keys(
    s: &Store,
    conn: &mut SqliteConnection,
    group: &str,
    page: i64,
    size: i64,
) -> Result<Value> {
    const MEMBERSHIP: &str = "FROM personal_keys k WHERE k.deleted_at IS NULL AND
        (k.group_id=? OR EXISTS (SELECT 1 FROM json_each(k.ordered_groups) WHERE value=?1))";
    let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) {MEMBERSHIP}"))
        .bind(group)
        .fetch_one(&mut *conn)
        .await?;
    let keys: Vec<Row> = sqlx::query_as(&format!(
        "SELECT k.* {MEMBERSHIP} ORDER BY k.id DESC LIMIT ?2 OFFSET ?3"
    ))
    .bind(group)
    .bind(size)
    .bind((page - 1) * size)
    .fetch_all(&mut *conn)
    .await?;
    let ids = json!(keys.iter().map(|row| &row.user_id).collect::<Vec<_>>()).to_string();
    let owners = crate::user_directory::subscription_users(conn, &ids)
        .await
        .map_err(|_| Error::Storage)?;
    let mut items = Vec::with_capacity(keys.len());
    for mut row in keys {
        let owner = owners.get(&row.user_id);
        // ListByGroupID checks all memberships but loads only the primary group ID into its DTO.
        row.ordered_groups = None;
        let mut key = row.display(s, conn, None).await?;
        if let Some(owner) = owner {
            key["user"] = owner.clone();
        }
        items.push(key);
    }
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":((total-1).max(0)/size)+1}),
    )
}

// The owner panel combines active request slots with still-open Live calls.
pub(super) async fn current_counts<'a>(
    store: &Store,
    conn: &mut SqliteConnection,
    owner: &str,
    ids: impl Iterator<Item = &'a str>,
) -> Result<std::collections::HashMap<String, i64>> {
    let now: chrono::DateTime<Utc> = SystemTime::now().into();
    let live: Vec<(String, i64)> = sqlx::query_as(
        "SELECT key_id,count(DISTINCT slot) FROM live_key_concurrency_slots
         WHERE user_id=? AND until_ms>? GROUP BY key_id",
    )
    .bind(owner)
    .bind(now.timestamp_millis())
    .fetch_all(conn)
    .await?;
    let mut counts = store.2.personal_keys.active_counts(ids);
    for (id, sessions) in live {
        *counts.entry(id).or_default() += sessions;
    }
    Ok(counts)
}

pub(super) async fn list(
    s: &Store,
    conn: &mut SqliteConnection,
    owner: &str,
    q: Filters,
    lang: &str,
    owner_panel: bool,
) -> Result<Value> {
    let positive = |s: &str| {
        s.parse::<usize>()
            .ok()
            .filter(|&n| n > 0 && s.bytes().all(|b| b.is_ascii_digit()))
    };
    let size = positive(if q.page_size.is_empty() {
        &q.limit
    } else {
        &q.page_size
    })
    .filter(|&n| n <= 1000)
    .unwrap_or(20);
    let page = positive(&q.page)
        .unwrap_or(1)
        .min(isize::MAX as usize / size);
    let field = match q
        .sort_by
        .as_deref()
        .unwrap_or("created_at")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "name" => "k.name",
        "status" => "k.status",
        "group" => "g.name",
        "expires_at" => "k.expires_at",
        "last_used_at" => "k.last_used_at",
        "created_at" => "k.created_at",
        _ => "k.id",
    };
    let direction = if q.sort_order.trim().eq_ignore_ascii_case("asc") {
        "ASC"
    } else {
        "DESC"
    };
    let nulls = if field == "g.name" || direction == "ASC" {
        "LAST"
    } else {
        "FIRST"
    };
    // Upstream bounds each owner's non-deleted keys. Search decrypted substrings only in that owner's rows.
    let sql = format!(
        "SELECT k.* FROM personal_keys k LEFT JOIN groups g ON g.id=k.group_id WHERE k.user_id=?1 AND k.deleted_at IS NULL AND (?2='' OR k.status=?2) AND (?3 IS NULL OR k.group_id=?3) ORDER BY {field} {direction} NULLS {nulls},k.id {direction}"
    );
    let group = uuid::Uuid::parse_str(q.group_id.trim())
        .ok()
        .map(|id| id.to_string());
    let mut rows: Vec<Row> = sqlx::query_as(&sql)
        .bind(owner)
        .bind(&q.status)
        .bind(group)
        .fetch_all(&mut *conn)
        .await?;
    let counts = if owner_panel {
        current_counts(s, conn, owner, rows.iter().map(|row| row.id.as_str())).await?
    } else {
        Default::default()
    };
    let count = |row: &Row| counts.get(&row.id).copied().unwrap_or(0);
    if owner_panel
        && q.sort_by
            .as_deref()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("current_concurrency"))
    {
        rows.sort_unstable_by(|a, b| {
            let order = count(a).cmp(&count(b)).then_with(|| a.id.cmp(&b.id));
            if direction == "ASC" {
                order
            } else {
                order.reverse()
            }
        });
    }
    let search = q
        .search
        .trim()
        .chars()
        .take(100)
        .collect::<String>()
        .to_lowercase();
    let mut items = Vec::new();
    let mut total = 0usize;
    let mut page_ids = Vec::new();
    for row in rows {
        if !search.is_empty()
            && !row.name.to_lowercase().contains(&search)
            && !row.secret(s)?.to_ascii_lowercase().contains(&search)
        {
            continue;
        }
        if total >= (page - 1) * size && items.len() < size {
            let concurrent = count(&row);
            page_ids.push(row.id.clone());
            let mut item = row.display(s, conn, Some(lang)).await?;
            item["current_concurrency"] = json!(concurrent);
            items.push(item);
        }
        total += 1;
    }
    if !page_ids.is_empty() {
        let ips: Vec<Option<String>> = sqlx::query_scalar(
            "SELECT (SELECT ip FROM (
                SELECT m.ip_address AS ip, m.measured_us, m.id FROM message_calls m
                WHERE m.user_id=?1 AND m.key_id=page.value AND m.state='settled' AND m.ip_address IS NOT NULL
                  AND NOT EXISTS(SELECT 1 FROM native_usage_removed d WHERE d.id=m.id)
                UNION ALL
                SELECT h.doc->>'ip_address', h.measured_us, h.id FROM legacy_usage_history h
                WHERE h.user_id=?1 AND h.key_id=page.value AND (h.doc->>'ip_address')<>''
             ) ORDER BY measured_us DESC,id DESC LIMIT 1)
             FROM json_each(?2) AS page ORDER BY page.key",
        )
        .bind(owner)
        .bind(serde_json::to_string(&page_ids)?)
        .fetch_all(conn)
        .await?;
        for (item, ip) in items.iter_mut().zip(ips) {
            item["last_used_ip"] = json!(ip);
        }
    }
    Ok(
        json!({"items":items,"page":page,"page_size":size,"total":total,"pages":total.div_ceil(size).max(1)}),
    )
}
