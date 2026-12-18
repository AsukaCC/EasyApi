mod matrix;
use super::{
    Error,
    config::{Document, Thresholds},
    filter,
    metrics::{Counts, Histogram, Viewer},
    repo,
    window::{Coverage, Window, timestamp},
};
use crate::{Store, auth::scoped::AdminCredential, groups, settings::channel_monitor};
use axum::{
    extract::{RawQuery, State},
    http::HeaderMap,
    response::Response,
};
use matrix::GroupBy;
use serde_json::{Value, json};
use sqlx::{FromRow, Row, SqliteConnection};
use std::collections::BTreeMap;

#[derive(Copy, Clone)]
enum View {
    Snapshot,
    Models,
    Matrix(GroupBy),
}

#[derive(Clone, Copy)]
pub(super) enum Page {
    Snapshot,
    Models,
    Matrix,
}
impl Page {
    fn view(self, query: &str) -> Result<View, Error> {
        Ok(match self {
            Self::Snapshot => View::Snapshot,
            Self::Models => View::Models,
            Self::Matrix => View::Matrix(GroupBy::parse(query)?),
        })
    }
}
pub(super) async fn admin(
    axum::Extension(page): axum::Extension<Page>,
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(q): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    repo::authorize(&mut tx, &actor).await?;
    let query = q.as_deref().unwrap_or("");
    let result = load(
        &mut tx,
        &Window::parse(query)?,
        page.view(query)?,
        Viewer {
            admin: true,
            hide_tp: false,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(groups::success(result))
}
pub(super) async fn user(
    axum::Extension(page): axum::Extension<Page>,
    State(store): State<Store>,
    headers: HeaderMap,
    RawQuery(q): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    let (_, role) = store.panel_owner_role_on(&mut tx, &headers).await?;
    let settings = channel_monitor::read(&mut tx).await?;
    if role != "admin" && !settings.user_available {
        return Err(Error::Hidden);
    }
    if !settings.runtime.channel_monitor_enabled {
        return Err(Error::Disabled);
    }
    let query = q.as_deref().unwrap_or("");
    let result = load(
        &mut tx,
        &Window::parse(query)?,
        page.view(query)?,
        Viewer {
            admin: false,
            hide_tp: settings.runtime.channel_monitor_hide_throughput,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(groups::success(result))
}

pub(super) async fn public_matrix(
    State(store): State<Store>,
    RawQuery(q): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    let settings = channel_monitor::read(&mut tx).await?;
    if !settings.user_available {
        return Err(Error::Hidden);
    }
    if !settings.runtime.channel_monitor_enabled {
        return Err(Error::Disabled);
    }
    let query = q.as_deref().unwrap_or("");
    let data = load(
        &mut tx,
        &Window::parse(query)?,
        Page::Matrix.view(query)?,
        Viewer {
            admin: false,
            hide_tp: settings.runtime.channel_monitor_hide_throughput,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(groups::success(data))
}

#[derive(Default, Eq, Ord, PartialEq, PartialOrd, FromRow)]
struct Key {
    whole: bool,
    time_us: i64,
    platform: String,
    display_model: String,
    group_id: String,
}
#[derive(Default, FromRow)]
struct Facts {
    #[sqlx(flatten)]
    counts: Counts,
    affected: i64,
    attempts: i64,
}
#[derive(Default)]
struct Series {
    rate_units: i64,
    facts: Facts,
    ignored: i64,
    ttft: Histogram,
    duration: Histogram,
}
impl Series {
    fn render(
        &self,
        minutes: f64,
        viewer: Viewer,
        thresholds: &Thresholds,
    ) -> Result<(i64, Value, Value), Error> {
        let c = &self.facts.counts;
        let mut metrics = c.render(
            minutes,
            self.ignored,
            Some(&self.ttft),
            Some(&self.duration),
            viewer,
        )?;
        // Counts::render checked these totals before producing the viewer projection.
        let requests = c.success + c.errors;
        let denominator = c.input + c.creation + c.reads;
        let health = thresholds.health(
            requests,
            metrics["error_rate"].as_f64().ok_or(Error::Storage)?,
            metrics["ttft"]["p50_ms"]
                .as_i64()
                .or(metrics["ttft"]["p95_ms"].as_i64()),
            c.ttft_count,
            metrics["cache_rate"].as_f64().ok_or(Error::Storage)?,
            denominator,
        );
        if viewer.admin {
            metrics["upstream_affected_requests"] = json!(self.facts.affected);
            metrics["upstream_attempt_count"] = json!(self.facts.attempts);
        }
        Ok((requests, metrics, health))
    }
}
fn seed_models(rows: &mut BTreeMap<Key, Series>, cfg: &Document, w: &Window) {
    for p in cfg
        .platforms
        .iter()
        .flatten()
        .filter(|p| p.enabled && (w.platforms.is_empty() || w.platforms.contains(&p.platform)))
    {
        let configured = p.models.as_deref().unwrap_or_default();
        let names = if configured.is_empty() {
            w.models.as_slice()
        } else {
            configured
        };
        for model in names
            .iter()
            .filter(|m| !m.is_empty() && (w.models.is_empty() || w.models.contains(m)))
        {
            rows.entry(Key {
                platform: p.platform.clone(),
                display_model: model.clone(),
                ..Key::default()
            })
            .or_default();
        }
    }
}

async fn load(
    db: &mut SqliteConnection,
    w: &Window,
    view: View,
    viewer: Viewer,
) -> Result<Value, Error> {
    let cfg = repo::load(db).await?;
    let mut document = json!(cfg);
    let coverage = Coverage::load(db, w).await?;
    let mut args = filter::bindings(w, &coverage, &document)?;
    let mut rows = BTreeMap::<Key, Series>::new();
    let mut scope = filter::scope();
    let mut group_info = BTreeMap::new();
    let (dims, join) = match view {
        View::Models => {
            seed_models(&mut rows, &cfg.doc, w);
            (
                format!(
                    "0 whole,0 time_us,m.platform platform,{} display_model,'' group_id",
                    filter::DISPLAY_MODEL
                ),
                "",
            )
        }
        View::Snapshot | View::Matrix(_) => {
            use sqlx::Arguments;
            args.add(w.bucket * 1_000_000).map_err(|_| Error::Storage)?;
            let (platform, model, group) = if let View::Matrix(group_by) = view {
                group_info = matrix::seed(db, &mut rows, &cfg.doc, w, group_by).await?;
                if group_by.has_group() {
                    scope.push_str(" AND m.group_id<>'' AND m.group_id<>'00000000-0000-0000-0000-000000000000'");
                }
                (
                    "m.platform",
                    if group_by.has_model() {
                        filter::DISPLAY_MODEL
                    } else {
                        "''"
                    },
                    if group_by.has_group() {
                        "m.group_id"
                    } else {
                        "''"
                    },
                )
            } else {
                rows.insert(
                    Key {
                        whole: true,
                        ..Key::default()
                    },
                    Series::default(),
                );
                ("''", "''", "''")
            };
            // Aggregate both the full span and its plotted time buckets from one source scan.
            (
                format!(
                    "k.whole whole,CASE WHEN k.whole THEN 0 ELSE m.bucket_us/?8*?8 END time_us,{platform} platform,{model} display_model,{group} group_id"
                ),
                "CROSS JOIN (SELECT 0 whole UNION ALL SELECT 1) k",
            )
        }
    };
    let facts=format!("SELECT {dims},sum(success_requests) success,sum(error_requests) errors,
        sum(input_tokens) input,sum(output_tokens) output,sum(cache_creation_tokens) creation,sum(cache_read_tokens) reads,
        sum(ttft_sum_ms) ttft_sum,sum(ttft_count) ttft_count,sum(duration_sum_ms) duration_sum,sum(duration_count) duration_count,
        sum(upstream_affected_requests) affected,sum(upstream_attempt_count) attempts FROM monitor_metrics m {join} {scope}
        GROUP BY 1,2,3,4,5");
    for row in sqlx::query_with(&facts, args.clone())
        .fetch_all(&mut *db)
        .await?
    {
        rows.entry(Key::from_row(&row)?).or_default().facts = Facts::from_row(&row)?;
    }
    let hist=format!("SELECT {dims},metric,upper_bound_ms,sum(sample_count) samples FROM monitor_latency_histograms m {join} {scope}
        AND user_id='00000000-0000-0000-0000-000000000000' GROUP BY 1,2,3,4,5,6,7");
    for row in sqlx::query_with(&hist, args.clone())
        .fetch_all(&mut *db)
        .await?
    {
        if let Some(series) = rows.get_mut(&Key::from_row(&row)?) {
            let bins = match row.try_get::<&str, _>("metric")? {
                "ttft" => &mut series.ttft,
                "duration" => &mut series.duration,
                _ => return Err(Error::Storage),
            };
            bins.insert(row.try_get("upper_bound_ms")?, row.try_get("samples")?);
        }
    }
    let errors=format!("SELECT {dims},sum(error_requests) ignored FROM monitor_error_metrics m {join} {scope}
        AND taxonomy_version=1 AND error_category IN (SELECT value FROM json_each(?4,'$.ignored_error_categories'))
        GROUP BY 1,2,3,4,5");
    for row in sqlx::query_with(&errors, args).fetch_all(db).await? {
        if let Some(series) = rows.get_mut(&Key::from_row(&row)?) {
            series.ignored = row.try_get("ignored")?;
        }
    }
    let minutes = coverage.minutes();
    let limits = &cfg.doc.health_thresholds;
    match view {
        View::Matrix(group_by) => {
            matrix::render(group_by, group_info, rows, w, coverage, viewer, limits)
        }
        View::Snapshot => {
            let total = rows
                .remove(&Key {
                    whole: true,
                    ..Key::default()
                })
                .ok_or(Error::Storage)?;
            let (_, metrics, health) = total.render(minutes, viewer, limits)?;
            let mut trend = Vec::with_capacity(rows.len());
            for (key, series) in rows {
                let (_, m, h) = series.render(w.bucket as f64 / 60.0, viewer, limits)?;
                trend.push(json!({"bucket_start":timestamp(key.time_us)?,"metrics":m,"health":h}));
            }
            if !viewer.admin {
                document["group_ids"] = Value::Null;
                document["ignored_error_categories"] = Value::Null;
                document
                    .as_object_mut()
                    .ok_or(Error::Storage)?
                    .remove("updated_by");
                if let Some(platforms) = document["platforms"].as_array_mut() {
                    for p in platforms {
                        p["models"] = Value::Null;
                    }
                }
            }
            Ok(
                json!({"config":document,"coverage":coverage.document,"metrics":metrics,"health":health,"trend":trend}),
            )
        }
        View::Models => {
            let mut models = Vec::with_capacity(rows.len());
            for (key, series) in rows {
                let (requests, metrics, health) = series.render(minutes, viewer, limits)?;
                models.push((requests,json!({"platform":key.platform,"model":key.display_model,"metrics":metrics,"health":health})));
            }
            models.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
            let items: Vec<_> = models.into_iter().map(|(_, v)| v).collect();
            Ok(json!({"coverage":coverage.document,"items":items}))
        }
    }
}

#[cfg(test)]
mod tests;
