use super::{
    Error, filter,
    metrics::{Counts, Histogram, Viewer, ratio},
    repo,
    window::{Coverage, Window},
};
use crate::{Store, auth::scoped::AdminCredential, groups, settings::channel_monitor};
use axum::{
    extract::{RawQuery, State},
    http::HeaderMap,
    response::Response,
};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};
use std::collections::BTreeMap;

pub(super) async fn admin(
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(q): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    let owner = repo::authorize(&mut tx, &actor).await?;
    let data = load(
        &mut tx,
        &Window::parse(q.as_deref().unwrap_or(""))?,
        &owner,
        true,
        false,
    )
    .await?;
    tx.commit().await?;
    Ok(groups::success(data))
}
pub(super) async fn user(
    State(store): State<Store>,
    headers: HeaderMap,
    RawQuery(q): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    let (owner, role) = store.panel_owner_role_on(&mut tx, &headers).await?;
    let settings = channel_monitor::read(&mut tx).await?;
    if role != "admin" && !settings.user_available {
        return Err(Error::Hidden);
    }
    if !settings.runtime.channel_monitor_enabled {
        return Err(Error::Disabled);
    }
    let w = Window::parse(q.as_deref().unwrap_or(""))?;
    // On the public route even an administrator receives the viewer projection.
    let data = if settings.runtime.channel_monitor_hide_user_ranking {
        json!({"items":[],"coverage":Coverage::hidden()})
    } else {
        load(
            &mut tx,
            &w,
            &owner,
            false,
            settings.runtime.channel_monitor_hide_throughput,
        )
        .await?
    };
    tx.commit().await?;
    Ok(groups::success(data))
}

#[derive(Default, sqlx::FromRow)]
struct Entry {
    user_id: String,
    email: String,
    username: String,
    rank: i64,
    window_errors: i64,
    #[sqlx(flatten)]
    counts: Counts,
}

async fn load(
    db: &mut SqliteConnection,
    w: &Window,
    viewer: &str,
    admin: bool,
    hide_tp: bool,
) -> Result<Value, Error> {
    let cfg = json!(repo::document(db).await?);
    let coverage = Coverage::load(db, w).await?;
    let args = filter::bindings(w, &coverage, &cfg)?;
    let scope = filter::scope();
    let ranks=format!("WITH totals AS (
        SELECT m.user_id,sum(success_requests) success,sum(error_requests) errors,
          sum(input_tokens) input,sum(output_tokens) output,sum(cache_creation_tokens) creation,
          sum(cache_read_tokens) reads,sum(ttft_sum_ms) ttft_sum,sum(ttft_count) ttft_count,
          sum(duration_sum_ms) duration_sum,sum(duration_count) duration_count
        FROM monitor_user_metrics m {scope} GROUP BY m.user_id
    ), ranked AS (
        SELECT *,row_number() OVER(ORDER BY success+errors DESC,user_id) rank,sum(errors) OVER() window_errors
        FROM totals
    ) SELECT r.*,coalesce(u.email,'') email,coalesce(u.username,'') username FROM ranked r
      LEFT JOIN users u ON u.id=r.user_id WHERE r.rank<=10 OR r.user_id=?8 ORDER BY r.rank");
    let mut entries: Vec<Entry> = sqlx::query_as_with(&ranks, args.clone())
        .bind(viewer)
        .fetch_all(&mut *db)
        .await?;
    let ids = json!(entries.iter().map(|e| &e.user_id).collect::<Vec<_>>()).to_string();
    let ignored=format!("SELECT coalesce(sum(m.error_requests),0) FROM monitor_error_metrics m {scope}
        AND taxonomy_version=1 AND error_category IN (SELECT value FROM json_each(?4,'$.ignored_error_categories'))");
    let ignored: i64 = sqlx::query_scalar_with(&ignored, args.clone())
        .fetch_one(&mut *db)
        .await?;
    let hist=format!("SELECT m.user_id,m.metric,m.upper_bound_ms,sum(sample_count) samples
        FROM monitor_latency_histograms m {scope}
        AND m.user_id IN (SELECT value FROM json_each(?8)) AND m.user_id<>'00000000-0000-0000-0000-000000000000'
        GROUP BY m.user_id,m.metric,m.upper_bound_ms");
    let mut histograms: BTreeMap<(String, String), Histogram> = BTreeMap::new();
    for row in sqlx::query_with(&hist, args)
        .bind(ids)
        .fetch_all(db)
        .await?
    {
        histograms
            .entry((row.try_get("user_id")?, row.try_get("metric")?))
            .or_default()
            .insert(row.try_get("upper_bound_ms")?, row.try_get("samples")?);
    }
    if !entries.iter().any(|e| e.user_id == viewer) {
        entries.push(Entry {
            user_id: viewer.into(),
            ..Entry::default()
        });
    }
    let mut items = Vec::with_capacity(entries.len());
    for e in entries {
        let own = e.user_id == viewer;
        let adjusted = (e.counts.errors as f64 * ratio(ignored, e.window_errors).clamp(0.0, 1.0))
            .round() as i64;
        let hist = |kind: &str| histograms.get(&(e.user_id.clone(), kind.into()));
        let metrics = e.counts.render(
            coverage.minutes(),
            adjusted,
            hist("ttft"),
            hist("duration"),
            Viewer { admin, hide_tp },
        )?;
        let label = if !admin && !own {
            format!("Other user #{}", items.len() + 1)
        } else if own && (!admin || e.rank == 0) {
            "Me".into()
        } else if e.username.is_empty() {
            e.email.clone()
        } else {
            e.username.clone()
        };
        let mut row = json!({"rank":e.rank,"is_self":own,"can_drilldown":admin||own,"display_label":label,"metrics":metrics});
        if admin || own {
            row["user_id"] = json!(e.user_id);
            if !e.email.is_empty() {
                row["email"] = json!(e.email);
            }
            if !e.username.is_empty() {
                row["username"] = json!(e.username);
            }
        }
        items.push(row);
    }
    Ok(json!({"coverage":coverage.document,"items":items}))
}

#[cfg(test)]
mod tests;
