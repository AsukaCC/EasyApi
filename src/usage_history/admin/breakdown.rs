//! The original chart drill-down and token ranking tab share this read-only query.
use super::{
    Query, repo,
    stats::{Bucket, Measures},
};
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use crate::{
    Store,
    usage_history::{
        Error, INCOMPLETE, Result,
        filters::{Params, boolean, dashboard_dates, dashboard_range},
        ok,
    },
};
use axum::{
    extract::{RawQuery, State},
    response::Response,
};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, SqliteConnection};
use std::{cmp::Reverse, collections::BTreeMap};

struct Dimension<'a> {
    model: &'a str,
    source: &'a str,
    endpoint: &'a str,
    endpoint_type: &'a str,
    sort: &'a str,
    limit: usize,
}

impl<'a> Dimension<'a> {
    fn parse(p: &'a Params<'_>) -> Result<Self> {
        let source = p.get("model_source").unwrap_or("requested").trim();
        if !matches!(source, "requested" | "upstream" | "mapping") {
            return Err(Error::Http(
                400,
                "",
                "Invalid model_source, use requested/upstream/mapping",
            ));
        }
        Ok(Self {
            model: p.raw("model"),
            source,
            endpoint: p.raw("endpoint"),
            endpoint_type: p.raw("endpoint_type"),
            sort: p.raw("sort_by").trim(),
            limit: p
                .raw("limit")
                .parse()
                .ok()
                .filter(|n| (1..=200).contains(n))
                .unwrap_or(50),
        })
    }
}

pub(super) async fn handle(
    State((s, site)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    actor: AdminCredential,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    actor
        .actor_on(&mut tx, ScopedPermission::DashboardRead)
        .await?;
    let p = Params::parse(raw.as_deref().unwrap_or(""));
    let mut q = Query::parse(&p.breakdown_filters(), site, false, false)?;
    q.f.stream = boolean(p.raw("stream"), "").ok();
    let d = Dimension::parse(&p)?;
    let (start, end) = dashboard_range(&p, q.f.zone);
    q.f.start = Some(start);
    q.f.end = Some(end);
    repo::bind_source(&mut tx, &mut q).await?;
    let users = collect(&mut tx, &q, &d).await?;
    tx.commit().await?;
    let mut data = dashboard_dates(start, end, q.f.zone)?;
    data["users"] = Value::Array(users);
    Ok(ok(data))
}

#[derive(sqlx::FromRow)]
struct Entry {
    archived: bool,
    user_id: String,
    email: String,
    missing_model: bool,
    #[sqlx(flatten)]
    amounts: Measures,
}

async fn collect(db: &mut SqliteConnection, q: &Query, d: &Dimension<'_>) -> Result<Vec<Value>> {
    // Before requested-model capture, a native receipt can have a known upstream but unknown alias.
    let needs_alias = !d.model.is_empty() && d.source != "upstream";
    let mut b = QueryBuilder::new(
        "SELECT m.archived,m.user_id,coalesce(u.email,'System test') AS email,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,",
    );
    b.push("m.account_base,m.rate").push(if needs_alias {
        ",(m.requested_model IS NULL) AS missing_model"
    } else {
        ",0 AS missing_model"
    });
    let mut b = repo::scoped(b, "", q, false, false);
    if !d.endpoint.is_empty() {
        // The upstream drill-down compares the raw endpoint, not its 'unknown' chart label.
        b.push(" AND (");
        match d.endpoint_type {
            "upstream" => b.push("m.upstream_path"),
            "path" => b.push("m.inbound_path || ' -> ' || m.upstream_path"),
            _ => b.push("m.inbound_path"),
        };
        b.push(")=").push_bind(d.endpoint);
    }
    if !d.model.is_empty() {
        b.push(" AND (");
        match d.source {
            "upstream" => b.push("m.upstream_model"),
            "mapping" => b
                .push("m.requested_model || ' -> ' || ")
                .push("m.upstream_model"),
            _ => b.push("m.requested_model"),
        };
        b.push("=").push_bind(d.model);
        if needs_alias {
            b.push(" OR m.requested_model IS NULL");
        }
        b.push(")");
    }
    b.push(" ORDER BY m.user_id");
    let mut rows = b.build_query_as::<Entry>().fetch(db);
    let mut top = BTreeMap::new();
    let mut current: Option<(String, String, Bucket)> = None;
    while let Some(e) = rows.try_next().await? {
        if e.missing_model {
            return Err(INCOMPLETE);
        }
        if current.as_ref().is_some_and(|(id, _, _)| id != &e.user_id)
            && let Some(row) = current.take()
        {
            retain(&mut top, row, d);
        }
        let bucket = &mut current
            .get_or_insert_with(|| (e.user_id, e.email, Bucket::default()))
            .2;
        let (base, paid) = e.amounts.usage_costs(e.archived)?;
        bucket.add(
            &e.amounts,
            (base, paid, e.amounts.account_cost(base, e.archived)?),
        )?;
    }
    if let Some(row) = current {
        retain(&mut top, row, d);
    }
    Ok(top
        .into_iter()
        .map(|((_, id), (email, bucket))| {
            let mut row = bucket.row(false);
            let t = bucket.total;
            row["user_id"] = json!(id);
            row["email"] = json!(email);
            row["input_tokens"] = json!(t.input);
            row["output_tokens"] = json!(t.output);
            row["cache_tokens"] = json!(t.create + t.read);
            row
        })
        .collect())
}

// Streaming by owner keeps one partial sum and at most `limit` finished users in Rust.
type Top = BTreeMap<(Reverse<i128>, String), (String, Bucket)>;
fn retain(top: &mut Top, (id, email, bucket): (String, String, Bucket), d: &Dimension<'_>) {
    let t = &bucket.total;
    let metric = match d.sort {
        "requests" => i128::from(t.requests),
        "total_tokens" => t.tokens.into(),
        "input_tokens" => t.input.into(),
        "output_tokens" => t.output.into(),
        "cache_tokens" => (t.create + t.read).into(),
        "cost" => t.base,
        _ => t.paid,
    };
    top.insert((Reverse(metric), id), (email, bucket));
    if top.len() > d.limit {
        top.pop_last();
    }
}
