use super::{
    Error,
    aggregate::CATEGORY,
    filter,
    metrics::ratio,
    repo,
    window::{Coverage, Window},
};
use serde_json::{Value, json};
use sqlx::{SqliteConnection, sqlite::SqliteArguments};
use std::collections::BTreeMap;

#[derive(sqlx::FromRow)]
struct Detail {
    category: String,
    platform: String,
    model: String,
    kind: String,
    status: i64,
    upstream: i64,
    message: String,
    n: i64,
}

async fn details(
    db: &mut SqliteConnection,
    args: SqliteArguments<'static>,
) -> Result<BTreeMap<String, Vec<Value>>, Error> {
    let native: Option<bool> =
        sqlx::query_scalar("SELECT native_dispatch FROM installation WHERE singleton=1")
            .fetch_optional(&mut *db)
            .await?;
    let source = if native == Some(true) {
        include_str!("errors/native.sql").replace("{category}", CATEGORY)
    } else {
        include_str!("errors/imported.sql").into()
    };
    // The fixed repository limits distinct upstream samples before filtering
    // display models. Each sample retains its original grouping tag after masking.
    let sql=format!("WITH source AS ({source}), ranked AS (
        SELECT m.category,m.platform,m.group_id,m.model raw_model,{display} model,m.kind,m.status,m.upstream,
               m.message,m.tag,count(*) n
        FROM source m CROSS JOIN json_each(?4,'$.platforms') p
        WHERE ?1>0 {scope}
        GROUP BY m.platform,m.group_id,m.model,m.category,m.kind,m.status,m.upstream,m.message,m.tag
        ORDER BY n DESC,m.platform,m.group_id,m.model,m.category,m.tag LIMIT 400)
        SELECT * FROM ranked WHERE json_array_length(?7)=0 OR model IN (SELECT value FROM json_each(?7))
        ORDER BY n DESC,platform,group_id,raw_model,category,tag",display=filter::DISPLAY_MODEL,scope=filter::PLATFORM_GROUP);
    let mut out = BTreeMap::<String, Vec<Value>>::new();
    for d in sqlx::query_as_with::<_, Detail, _>(&sql, args)
        .fetch_all(db)
        .await?
    {
        let entries = out.entry(d.category).or_default();
        if entries.len() >= 5 {
            continue;
        }
        let mut v = json!({"count":d.n});
        for (k, s) in [
            ("platform", d.platform),
            ("model", d.model),
            ("error_type", d.kind),
            ("message", d.message),
        ] {
            if !s.is_empty() {
                v[k] = json!(s);
            }
        }
        for (k, n) in [
            ("status_code", d.status),
            ("upstream_status_code", d.upstream),
        ] {
            if n != 0 {
                v[k] = json!(n);
            }
        }
        entries.push(v);
    }
    Ok(out)
}

pub(super) async fn load(
    db: &mut SqliteConnection,
    query: &str,
    admin: bool,
) -> Result<Value, Error> {
    let w = Window::parse(query)?;
    let cfg = json!(repo::document(db).await?);
    let coverage = Coverage::load(db, &w).await?;
    let args = filter::bindings(&w, &coverage, &cfg)?;
    let sql=format!("WITH counts AS (SELECT coalesce(nullif(m.error_category,''),'other') category,sum(m.error_requests) n
        FROM monitor_error_metrics m {} AND m.taxonomy_version=1 GROUP BY 1)
        SELECT category,n,sum(n) OVER() total,category IN (SELECT value FROM json_each(?4,'$.ignored_error_categories')) ignored
        FROM counts ORDER BY ignored,n DESC,category",filter::scope());
    let counts: Vec<(String, i64, i64, bool)> = sqlx::query_as_with(&sql, args.clone())
        .fetch_all(&mut *db)
        .await?;
    let mut samples = if admin && !counts.is_empty() {
        details(db, args).await?
    } else {
        BTreeMap::new()
    };
    let items:Vec<_>=counts.into_iter().map(|(category,n,total,ignored)|{
        let mut v=json!({"category":category,"count":if admin{n}else{0},"rate":ratio(n,total),"ignored":ignored});
        if let Some(group)=samples.remove(&category){v["details"]=json!(group);}
        v
    }).collect();
    Ok(json!({"coverage":coverage.document,"items":items}))
}

#[cfg(test)]
mod tests;
