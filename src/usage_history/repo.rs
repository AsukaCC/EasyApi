use super::{Error, INCOMPLETE, NOT_FOUND, Result, filters::Filters, record::Record};
use crate::groups::{self, point_number};
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
use std::collections::HashMap;

pub(super) const RECORD: &str = "SELECT m.id,m.kind,m.public_request_id,m.user_id,m.key_id,m.account_id,m.group_id,m.subscription_id,m.requested_model,m.mode,m.video_meter,m.image_output,m.generated_image_tokens,(m.gemini_image_output+m.antigravity_image_output) AS gemini_image_output,m.gemini_image_count,CASE WHEN m.gemini_image_quote IS NOT NULL THEN coalesce(json_extract(m.gemini_image_quote,'$.size'),'2K') END AS gemini_image_size,json_extract(m.gemini_image_quote,'$.input_size') AS gemini_input_size,m.effective_image_input AS image_input_tokens,m.image_cached_tokens,m.input_tokens,m.output_tokens,m.cached_input,m.haiku_read,m.haiku_create,m.haiku_5m,m.haiku_1h,m.responses_write,m.responses_write_30m,m.responses_write_12h,m.chat_write_5m,m.chat_write_1h,m.tariff,m.price_version,coalesce(m.tier_price_quote,m.response_price_quote,m.group_text_quote,m.haiku_text_quote,m.responses_catalog_quote) AS group_text_quote,coalesce(m.settled_service_tier,m.responses_service_tier) AS responses_service_tier,m.responses_service_tier AS requested_service_tier,m.observed_service_tier,m.anthropic_stream,m.responses_http_stream,m.compaction AS native_compaction_v2,m.cache_ttl_overridden,m.endpoint,m.first_token_ms,m.requested_reasoning_effort,CASE WHEN m.gemini_action IS NOT NULL THEN m.requested_reasoning_effort ELSE m.reasoning_effort END AS reasoning_effort,m.rate_e8,m.final_rate_e4,m.account_rate_e4,m.account_stats_cost,m.base_cost,m.actual_cost,m.duration_ms,m.measured_us,m.ip_address,k.name AS key_name";
pub(super) const KEY_JOIN: &str =
    " LEFT JOIN personal_keys k ON k.id=m.key_id AND k.user_id=m.user_id AND k.deleted_at IS NULL";
pub(super) fn table(archive: bool) -> &'static str {
    if archive {
        "legacy_usage_history"
    } else {
        "visible_native_usage_history"
    }
}
pub(super) fn cost_e10(raw: &str, archive: bool) -> Result<i128> {
    receipt_units(raw, archive).ok_or(Error::Storage)
}
pub(crate) fn receipt_units(raw: &str, archive: bool) -> Option<i128> {
    if archive {
        crate::usage_cost_e10(raw)
    } else {
        groups::key_limit_units(raw)
            .and_then(|v| v.checked_mul(100))
            .or_else(|| crate::usage_cost_e10(raw))
    }
}
pub(super) fn scope<'a>(
    select: &'static str,
    join: &'static str,
    owner: &'a str,
    f: &'a Filters,
    missing: bool,
) -> QueryBuilder<'a, Sqlite> {
    let mut q = QueryBuilder::new(select);
    q.push(" FROM personal_usage_history m")
        .push(join)
        .push(" WHERE m.archived<=")
        .push_bind(f.archive)
        .push(" AND m.user_id=")
        .push_bind(owner);
    filter_rows(&mut q, f, missing);
    q
}
pub(super) fn filter_rows<'a>(q: &mut QueryBuilder<'a, Sqlite>, f: &'a Filters, missing: bool) {
    if let Some(x) = &f.key {
        q.push(" AND m.key_id=").push_bind(x);
    }
    if let Some(x) = &f.group {
        q.push(" AND m.group_id=").push_bind(x);
    }
    if let Some(x) = f.start {
        q.push(" AND m.measured_us>=").push_bind(x);
    }
    if let Some(x) = f.end {
        q.push(" AND m.measured_us<").push_bind(x);
    }
    if let Some(kind) = &f.kind {
        if kind == "unknown" {
            q.push(" AND m.raw_kind=0");
        } else {
            q.push(" AND m.kind=").push_bind(kind);
        }
    }
    if let Some(x) = f.stream {
        q.push(" AND m.raw_stream=").push_bind(x);
    }
    if let Some(x) = f.compaction {
        q.push(" AND m.compaction=").push_bind(x);
    }
    if let Some(x) = f.billing {
        q.push(" AND m.billing_type=").push_bind(x);
    }
    if let Some(x) = &f.mode {
        q.push(" AND m.mode=").push_bind(x);
    }
    if missing {
        q.push(" AND m.requested_model IS NULL");
    } else if let Some(x) = &f.model {
        q.push(" AND m.requested_model=").push_bind(x);
    }
}
pub(super) async fn archived(db: &mut SqliteConnection) -> Result<bool> {
    match sqlx::query_as::<_,(bool,bool)>("SELECT native_dispatch, EXISTS(SELECT 1 FROM legacy_usage_manifest WHERE singleton=1) FROM installation WHERE singleton=1").fetch_optional(db).await? {
        Some((true,false))=>Ok(false),Some((false,true))=>Ok(true),_=>Err(INCOMPLETE)
    }
}
pub(super) async fn check(db: &mut SqliteConnection, owner: &str, f: &Filters) -> Result<bool> {
    check_with_denial(
        db,
        owner,
        f,
        "Not authorized to access this API key's usage records",
    )
    .await
}
pub(super) async fn check_with_denial(
    db: &mut SqliteConnection,
    owner: &str,
    f: &Filters,
    denial: &'static str,
) -> Result<bool> {
    if let Some(key) = &f.key {
        let user: Option<String> = sqlx::query_scalar(
            "SELECT user_id FROM personal_keys WHERE id=? AND deleted_at IS NULL",
        )
        .bind(key)
        .fetch_optional(&mut *db)
        .await?;
        match user.as_deref() {
            None => return Err(Error::Http(404, "API_KEY_NOT_FOUND", "api key not found")),
            Some(id) if id != owner => {
                return Err(Error::Http(403, "", denial));
            }
            _ => {}
        }
    }
    let archive = archived(db).await?;
    // An older receipt may match even when its client-facing model is unknown.
    // Check the entire filtered result before computing a total or applying LIMIT.
    if scope("SELECT 1", "", owner, f, true)
        .push(" LIMIT 1")
        .build()
        .fetch_optional(db)
        .await?
        .is_some()
    {
        return Err(INCOMPLETE);
    }
    Ok(archive)
}
fn list_scope<'a>(
    select: &'static str,
    join: &'static str,
    owner: &'a str,
    f: &'a Filters,
    cutoff: i64,
) -> QueryBuilder<'a, Sqlite> {
    let mut q = scope(select, join, owner, f, false);
    if f.archive {
        q.push(" AND (m.hide_old_test=0 OR m.measured_us>")
            .push_bind(cutoff)
            .push(")");
    }
    q
}
pub(super) async fn list(
    db: &mut SqliteConnection,
    owner: &str,
    f: &Filters,
    user: &Value,
    lang: &str,
) -> Result<Value> {
    let cutoff = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .timestamp_micros()
        - 7 * 86_400_000_000;
    let total: i64 = list_scope("SELECT count(*)", "", owner, f, cutoff)
        .build_query_scalar()
        .fetch_one(&mut *db)
        .await?;
    let dir = if f.ascending { " ASC" } else { " DESC" };
    let page: Vec<(String, bool)> = list_scope("SELECT m.id,m.archived", "", owner, f, cutoff)
        .push(" ORDER BY ")
        .push(f.order)
        .push(dir)
        .push(",m.id")
        .push(dir)
        .push(" LIMIT ")
        .push_bind(f.size)
        .push(" OFFSET ")
        .push_bind((f.page - 1) * f.size)
        .build_query_as()
        .fetch_all(&mut *db)
        .await?;
    // Fetch wide DTO fields only for this page, with at most one lookup
    // batch per source. Both queries share the count/page read transaction.
    let mut records = HashMap::with_capacity(page.len());
    for archive in [false, true] {
        let ids: Vec<_> = page
            .iter()
            .filter(|(_, a)| *a == archive)
            .map(|(id, _)| id)
            .collect();
        if ids.is_empty() {
            continue;
        }
        let mut query = QueryBuilder::<Sqlite>::new(if archive {
            "SELECT m.id,m.doc,k.name"
        } else {
            RECORD
        });
        query
            .push(" FROM ")
            .push(table(archive))
            .push(" m")
            .push(KEY_JOIN)
            .push(" WHERE m.user_id=")
            .push_bind(owner)
            .push(" AND m.id IN (SELECT value FROM json_each(")
            .push_bind(json!(ids).to_string())
            .push("))");
        if archive {
            for (id, raw, name) in query
                .build_query_as::<(String, String, Option<String>)>()
                .fetch_all(&mut *db)
                .await?
            {
                let mut v: Value = serde_json::from_str(&raw).map_err(|_| Error::Storage)?;
                if let Some(name) = name {
                    v["api_key"] = json!({"id":v["api_key_id"],"user_id":owner,"name":name});
                }
                records.insert((id, true), v);
            }
        } else {
            for r in query.build_query_as::<Record>().fetch_all(&mut *db).await? {
                records.insert((r.id.clone(), false), r.dto(true)?);
            }
        }
    }
    let mut items = page
        .iter()
        .map(|key| records.remove(key).ok_or(Error::Storage))
        .collect::<Result<Vec<_>>>()?;
    let mut groups = HashMap::new();
    for v in &mut items {
        if let Some(id) = v["group_id"].as_str().map(str::to_owned) {
            if !groups.contains_key(&id) {
                groups.insert(
                    id.clone(),
                    groups::key_group(db, &id, lang)
                        .await
                        .map_err(|_| Error::Storage)?,
                );
            }
            if let Some(Some(g)) = groups.get(&id) {
                v["group"] = g.clone();
            }
        }
        v["user"] = user.clone();
    }
    Ok(
        json!({"items":items,"total":total,"page":f.page,"page_size":f.size,"pages":(total/f.size+i64::from(total%f.size!=0)).max(1)}),
    )
}
pub(super) async fn detail(db: &mut SqliteConnection, owner: &str, id: &str) -> Result<Value> {
    let archive = archived(db).await?;
    // Match the source's 403 for another owner's existing record without
    // loading their usage, account or key details into this response path.
    let actual: Option<(String, bool)> = sqlx::query_as(
        "SELECT user_id,archived FROM personal_usage_history WHERE id=? AND archived<=?",
    )
    .bind(id)
    .bind(archive)
    .fetch_optional(&mut *db)
    .await?;
    let (actual_owner, archive) = actual.ok_or(NOT_FOUND)?;
    if actual_owner != owner {
        return Err(Error::Http(403, "", "Not authorized to access this record"));
    }
    if archive {
        let doc: String =
            sqlx::query_scalar("SELECT doc FROM legacy_usage_history WHERE id=? AND user_id=?")
                .bind(id)
                .bind(owner)
                .fetch_one(db)
                .await?;
        return serde_json::from_str(&doc).map_err(|_| Error::Storage);
    }
    QueryBuilder::<Sqlite>::new(RECORD)
        .push(" FROM visible_native_usage_history m")
        .push(KEY_JOIN)
        .push(" WHERE m.id=")
        .push_bind(id)
        .push(" AND m.user_id=")
        .push_bind(owner)
        .build_query_as::<Record>()
        .fetch_one(db)
        .await?
        .dto(false)
}

pub(super) async fn stats(db: &mut SqliteConnection, owner: &str, f: &Filters) -> Result<Value> {
    let mut q = scope(
        "SELECT input_tokens,output_tokens,cache_create,cache_read,base_cost,actual_cost,duration_ms,endpoint,archived",
        "",
        owner,
        f,
        false,
    );
    // SQLite SUM(TEXT) converts money to floating point. Stream only projected
    // columns and sum exact fixed-point units with bounded memory instead.
    let mut rows = q
        .build_query_as::<(
            i64,
            i64,
            i64,
            i64,
            String,
            String,
            Option<i64>,
            String,
            bool,
        )>()
        .fetch(db);
    let (mut duration, mut timed) = (0_i128, 0_i64);
    let mut total = super::charts::Total::default();
    let mut endpoints = std::collections::BTreeMap::<_, super::charts::Total>::new();
    while let Some((i, o, c, r, b, p, d, path, archive)) = rows.try_next().await? {
        let (b, p) = (cost_e10(&b, archive)?, cost_e10(&p, archive)?);
        total.add([i, o, c, r], b, p)?;
        endpoints.entry(path).or_default().add([i, o, c, r], b, p)?;
        if let Some(d) = d {
            duration += i128::from(d);
            timed += 1;
        }
    }
    let super::charts::Total {
        requests,
        input,
        output,
        tokens,
        create,
        read,
        base,
        paid,
    } = total;
    let (base, paid) = (point_number(base, 10), point_number(paid, 10));
    let mut v = json!({"total_requests":requests,"total_input_tokens":input,"total_output_tokens":output,"total_cache_tokens":create+read,"total_cache_creation_tokens":create,"total_cache_read_tokens":read,"total_tokens":tokens,"total_cost":base,"total_actual_cost":paid,"average_duration_ms": if timed>0{duration as f64/timed as f64}else{0.}});
    if requests > 0 {
        let mut endpoints: Vec<_> = endpoints.into_iter().collect();
        endpoints.sort_by_key(|(_, t)| std::cmp::Reverse(t.requests));
        v["endpoints"] = Value::Array(
            endpoints
                .into_iter()
                .map(|(path, t)| {
                    let mut r = t.row(false);
                    r["endpoint"] = json!(path);
                    r
                })
                .collect(),
        );
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::cost_e10;
    #[test]
    fn normalize_after_enforcing_the_source_precision() {
        assert_eq!(
            cost_e10("999999999999.99999999", false).ok(),
            Some((10_i128.pow(20) - 1) * 100)
        );
        assert!(cost_e10("999999999999.99999999", true).is_err());
        assert_eq!(cost_e10("0.0000000001", true).ok(), Some(1));
        assert_eq!(cost_e10("0.0000000001", false).ok(), Some(1));
    }
}
