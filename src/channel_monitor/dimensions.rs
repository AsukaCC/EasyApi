use super::{Error, repo, window::Window};

use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, BTreeSet};

fn ranked(rows: impl Iterator<Item = (i64, Value)>, admin: bool) -> Vec<Value> {
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    rows.into_iter()
        .map(|(n, mut v)| {
            v["request_count"] = json!(if admin { n } else { 0 });
            v
        })
        .collect()
}

#[derive(sqlx::FromRow)]
struct Fact {
    platform: String,
    group_id: String,
    name: String,
    group_platform: String,
    model: String,
    requests: i64,
}

pub(super) async fn load(
    db: &mut SqliteConnection,
    query: &str,
    admin: bool,
) -> Result<Value, Error> {
    let window = Window::parse(query)?;
    let cfg = repo::document(db).await?;
    let mut platforms = BTreeMap::<String, i64>::new();
    let mut models = BTreeMap::<(String, String), i64>::new();
    let mut allow = BTreeMap::<String, BTreeSet<String>>::new();
    for p in cfg.platforms.into_iter().flatten().filter(|p| p.enabled) {
        platforms.entry(p.platform.clone()).or_default();
        let names = allow.entry(p.platform.clone()).or_default();
        for model in p.models.into_iter().flatten() {
            names.insert(model.clone());
            models.entry((p.platform.clone(), model)).or_default();
        }
    }
    let group_ids = json!(cfg.group_ids).to_string();
    let mut groups = BTreeMap::new();
    let configured: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id,name,lower(coalesce(nullif(trim(platform),''),'unknown')) FROM managed_groups
         WHERE id IN (SELECT value FROM json_each(?)) AND status='active' AND deleted_at IS NULL",
    )
    .bind(&group_ids)
    .fetch_all(&mut *db)
    .await?;
    for (id, name, platform) in configured {
        groups.insert(id, (name, platform, 0i64));
    }
    let rows:Vec<Fact>=sqlx::query_as(
        "SELECT m.platform,m.group_id,m.model,coalesce(g.name,'') name,
                lower(coalesce(nullif(trim(g.platform),''),'unknown')) group_platform,
                sum(m.success_requests + m.error_requests) requests
         FROM monitor_metrics m JOIN monitor_watermarks w ON w.id=1
         LEFT JOIN groups g ON g.id=m.group_id AND g.id<>'00000000-0000-0000-0000-000000000000'
         WHERE w.last_successful_us IS NOT NULL AND m.bucket_seconds=?1
           AND m.bucket_us>=max(?2,coalesce(w.usage_coverage_start_us,?2),coalesce(w.error_coverage_start_us,?2))
           AND m.bucket_us<min(?3,w.data_through_us)
           AND m.platform IN (SELECT value FROM json_each(?4))
           AND (json_array_length(?5)=0 OR m.group_id IN (SELECT value FROM json_each(?5)))
         GROUP BY m.platform,m.group_id,m.model"
    ).bind(window.resolution).bind(window.start).bind(window.end)
     .bind(json!(platforms.keys().collect::<Vec<_>>()).to_string()).bind(group_ids).fetch_all(db).await?;
    for row in rows {
        let name = row.model.trim();
        let list = &allow[&row.platform];
        let display = if name.is_empty() || (!list.is_empty() && !list.contains(name)) {
            "__other__"
        } else {
            name
        };
        let add = |count: &mut i64| -> Result<(), Error> {
            *count = count.checked_add(row.requests).ok_or(Error::Storage)?;
            Ok(())
        };
        add(platforms.get_mut(&row.platform).ok_or(Error::Storage)?)?;
        add(models
            .entry((row.platform, display.to_owned()))
            .or_default())?;
        if row.group_id != "00000000-0000-0000-0000-000000000000" && !row.group_id.is_empty() {
            let group = groups
                .entry(row.group_id)
                .or_insert((row.name, row.group_platform, 0));
            add(&mut group.2)?;
        }
    }
    let platforms = ranked(
        platforms
            .into_iter()
            .map(|(p, n)| (n, json!({"value":p,"label":p}))),
        admin,
    );
    let models = ranked(
        models.into_iter().map(|((p, m), n)| {
            // The fixed repository serializes its platform-scoped map key as both value and label.
            let key = format!("{p}\0{m}");
            (n, json!({"value":key,"label":key,"platform":p}))
        }),
        admin,
    );
    let groups = ranked(
        groups
            .into_iter()
            .map(|(id, (name, p, n))| (n, json!({"id":id,"name":name,"platform":p}))),
        admin,
    );
    Ok(json!({"groups":groups,"models":models,"platforms":platforms}))
}
