use super::{Error, Result, rows};
use crate::{Store, usage_history::ListParams, wallet::Amount};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
use std::cmp::Ordering;

pub(super) struct Query<'a> {
    archived: bool,
    search: String,
    role: &'a str,
    status: &'a str,
    group: &'a str,
    key_group: Option<String>,
    attributes: std::collections::BTreeMap<String, String>,
    sort: String,
    usage: Option<super::usage::Sort>,
    order: &'static str,
    pub(super) subscriptions: bool,
}
impl<'a> Query<'a> {
    pub(super) fn parse(p: &'a ListParams<'_>, raw: &str, archived: bool) -> Result<Self> {
        let mut attributes = std::collections::BTreeMap::new();
        if !archived {
            for (k, _) in form_urlencoded::parse(raw.as_bytes()) {
                if let Some(id) = k
                    .strip_prefix("attr[")
                    .and_then(|s| s.strip_suffix(']'))
                    .and_then(|s| uuid::Uuid::parse_str(s.trim()).ok())
                {
                    let value = p.raw(&k);
                    if !value.is_empty() {
                        attributes
                            .entry(id.to_string())
                            .or_insert_with(|| super::attributes::ilike_pattern(value));
                    }
                }
            }
        }
        let sort = p
            .get("sort_by")
            .unwrap_or(if archived { "deleted_at" } else { "created_at" })
            .trim()
            .to_ascii_lowercase();
        let usage = super::usage::Sort::parse(&sort);
        Ok(Self {
            archived,
            attributes,
            search: p.raw("search").trim().chars().take(100).collect(),
            role: p.raw("role"),
            status: p.raw("status"),
            group: p.raw("group_name").trim(),
            key_group: uuid::Uuid::parse_str(p.raw("api_key_group_id").trim())
                .ok()
                .map(|id| id.to_string()),
            sort,
            usage,
            order: if p.raw("sort_order").trim().eq_ignore_ascii_case("asc") {
                " ASC"
            } else {
                " DESC"
            },
            subscriptions: !archived
                && !matches!(
                    p.raw("include_subscriptions")
                        .trim()
                        .to_ascii_lowercase()
                        .as_str(),
                    "0" | "false" | "no" | "off"
                ),
        })
    }
}
pub(crate) fn wallet_cmp(a: &str, b: &str) -> Ordering {
    fn sum(s: &str) -> Option<Amount> {
        let (a, b) = s.split_once(':')?;
        let mut n = Amount::parse(a)?;
        n.add(Amount::parse(b)?)?;
        Some(n)
    }
    sum(a).cmp(&sum(b))
}
pub(crate) fn time_cmp(a: &str, b: &str) -> Ordering {
    chrono::DateTime::parse_from_rfc3339(a)
        .ok()
        .cmp(&chrono::DateTime::parse_from_rfc3339(b).ok())
}

fn filter<'q>(b: &mut QueryBuilder<'q, Sqlite>, q: &'q Query<'_>, key_hits: &'q str) {
    b.push(" FROM users u JOIN user_directory_profiles d ON d.user_id=u.id JOIN wallet_balances w ON w.user_id=u.id WHERE u.deleted_at IS ").push(if q.archived{"NOT NULL"}else{"NULL"});
    if !q.archived {
        for (col, v) in [("u.status", q.status), ("u.role", q.role)] {
            if !v.is_empty() {
                b.push(" AND ").push(col).push("=").push_bind(v);
            }
        }
        if !q.group.is_empty() {
            b.push(" AND EXISTS(SELECT 1 FROM user_allowed_groups a JOIN groups g ON g.id=a.group_id WHERE a.user_id=u.id AND instr(lower(g.name),lower(").push_bind(q.group).push("))>0)");
        }
        if let Some(id) = &q.key_group {
            b.push(" AND EXISTS(SELECT 1 FROM personal_keys k WHERE k.user_id=u.id AND k.deleted_at IS NULL AND k.group_id=").push_bind(id).push(")");
        }
        if !q.attributes.is_empty() {
            // Relational division: every requested attribute must match on this user.
            b.push(" AND NOT EXISTS (SELECT 1 FROM json_each(")
                .push_bind(json!(q.attributes).to_string())
                .push(") f WHERE NOT EXISTS (SELECT 1 FROM user_attribute_values v WHERE v.user_id=u.id AND v.attribute_id=f.key AND v.value IS NOT NULL AND v.value REGEXP f.value))");
        }
    }
    if !q.search.is_empty() {
        b.push(" AND (");
        for col in ["u.email", "u.username", "d.notes"] {
            b.push("instr(lower(")
                .push(col)
                .push("),lower(")
                .push_bind(&q.search)
                .push("))>0 OR ");
        }
        b.push("u.id IN (SELECT value FROM json_each(")
            .push_bind(key_hits)
            .push(")))");
    }
}
// A native installation has neither manifest. A migrated directory needs both
// projections from the same snapshot source, even when the requested page is empty.
pub(crate) async fn history_source(db: &mut SqliteConnection) -> Result<&'static str> {
    let source: Option<(bool, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT i.native_dispatch,h.source_id,o.source_id FROM installation i
         LEFT JOIN legacy_usage_manifest h USING(singleton)
         LEFT JOIN legacy_group_override_manifest o USING(singleton) WHERE i.singleton=1",
    )
    .fetch_optional(db)
    .await?;
    match source {
        Some((true, None, None)) => Ok("visible_native_usage_history"),
        Some((false, Some(history), Some(overrides))) if history == overrides => {
            Ok("legacy_usage_history")
        }
        _ => Err(Error::Data),
    }
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    store: &Store,
    q: &Query<'_>,
    page: i64,
    size: i64,
    timezone: chrono_tz::Tz,
) -> Result<Value> {
    let history = history_source(db).await?;
    if !q.attributes.is_empty() {
        super::attributes::require_source(db).await?;
    }
    let missing:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users u LEFT JOIN user_directory_profiles d ON d.user_id=u.id LEFT JOIN wallet_balances w ON w.user_id=u.id WHERE d.user_id IS NULL OR w.user_id IS NULL)").fetch_one(&mut *db).await?;
    if missing {
        return Err(Error::Data);
    }
    let hits = if q.search.is_empty() {
        String::from("[]")
    } else {
        serde_json::to_string(
            &crate::personal_keys::owner_matches(db, &store.1, &q.search, q.archived)
                .await
                .map_err(|_| Error::Data)?,
        )
        .map_err(|_| Error::Data)?
    };
    let loads = if q.archived {
        std::collections::HashMap::new()
    } else {
        store
            .2
            .user_occupancy(db, None, std::time::SystemTime::now().into())
            .await?
            .into_iter()
            .filter(|(_, usage)| usage.active > 0)
            .map(|(id, usage)| (id, usage.active))
            .collect()
    };
    let mut b = QueryBuilder::new(COLUMNS);
    b.push(",(SELECT max(m.measured_us) FROM ")
        .push(history)
        .push(" m WHERE m.user_id=u.id) AS last_used_us ");
    let n = if let Some(metric) = q.usage {
        let mut candidates = QueryBuilder::new("SELECT u.id");
        filter(&mut candidates, q, &hits);
        let mut ids = candidates
            .build_query_scalar::<String>()
            .fetch_all(&mut *db)
            .await?;
        let n = ids.len() as i64;
        super::usage::sort_ids(db, history, &mut ids, metric, q.order == " ASC", timezone).await?;
        let offset = ((page - 1) * size).min(n) as usize;
        let page_ids = &ids[offset..(offset + size as usize).min(ids.len())];
        b.push(" FROM json_each(").push_bind(json!(page_ids).to_string())
            .push(") p JOIN users u ON u.id=p.value JOIN wallet_balances w ON w.user_id=u.id JOIN user_directory_profiles d ON d.user_id=u.id ORDER BY p.key");
        n
    } else {
        let mut count = QueryBuilder::new("SELECT count(*)");
        filter(&mut count, q, &hits);
        let n: i64 = count.build_query_scalar().fetch_one(&mut *db).await?;
        filter(&mut b, q, &hits);
        let sort = match q.sort.as_str() {
            "email" => "u.email",
            "username" => "u.username",
            "role" => "u.role",
            "status" => "u.status",
            "created_at" => "u.created_at COLLATE directory_time",
            "deleted_at" => "u.deleted_at COLLATE directory_time",
            "last_active_at" => "d.last_active_at COLLATE directory_time",
            "last_used_at" => "last_used_us",
            "balance" => "(w.recharge_balance || ':' || w.bonus_balance) COLLATE directory_wallet",
            "concurrency" if q.archived => "u.concurrency",
            _ => "u.id",
        };
        b.push(" ORDER BY ");
        if !q.archived && matches!(q.sort.as_str(), "concurrency" | "current_concurrency") {
            b.push("coalesce((SELECT value FROM json_each(")
                .push_bind(json!(loads).to_string())
                .push(") WHERE key=u.id),0)");
        } else {
            b.push(sort);
        }
        b.push(q.order)
            .push(if q.sort == "last_used_at" && q.order == " ASC" {
                " NULLS FIRST,u.id"
            } else {
                " NULLS LAST,u.id"
            })
            .push(q.order)
            .push(" LIMIT ")
            .push_bind(size)
            .push(" OFFSET ")
            .push_bind((page - 1) * size);
        n
    };
    let batch = b.build_query_as::<rows::Row>().fetch_all(&mut *db).await?;
    let projection = if q.archived {
        rows::Projection::ArchivedList
    } else {
        rows::Projection::CurrentList {
            loads: &loads,
            subscriptions: q.subscriptions,
        }
    };
    let items = rows::assemble(db, batch, projection).await?;
    Ok(
        json!({"items":items,"page":page,"page_size":size,"total":n,"pages":(n/size+i64::from(n%size!=0)).max(1)}),
    )
}

pub(super) const COLUMNS: &str = "SELECT u.id,u.email,u.username,u.role,u.status,u.concurrency,u.rpm_limit,u.created_at,u.updated_at,u.deleted_at,d.notes,d.last_active_at,d.notify_enabled,d.threshold_type,d.threshold_value,d.notice_emails,w.recharge_balance,w.bonus_balance,w.frozen_recharge_balance,w.frozen_bonus_balance,w.total_recharged";
