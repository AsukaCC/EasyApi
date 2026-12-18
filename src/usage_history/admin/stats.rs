use super::{Query, repo::scoped};
pub(super) use crate::usage_history::measures::{Bucket, Measures};
use crate::{groups::point_number, usage_history::Result};
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, SqliteConnection};
use std::{cmp::Reverse, collections::BTreeMap};

#[derive(sqlx::FromRow)]
struct Entry {
    archived: bool,
    #[sqlx(flatten)]
    amounts: Measures,
    duration_ms: Option<i64>,
    endpoint: String,
    upstream: String,
    mismatch: Option<bool>,
}
pub(super) async fn read(db: &mut SqliteConnection, q: &Query) -> Result<Value> {
    let b = QueryBuilder::new(
        "SELECT m.archived,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,
        m.duration_ms,m.endpoint,coalesce(nullif(trim(m.upstream_path),''),'unknown') AS upstream,m.mismatch,m.account_base,m.rate",
    );
    // Upstream intentionally omits the mismatch filter from endpoint distributions only.
    let mut b = scoped(b, "", q, false, false);
    let mut rows = b.build_query_as::<Entry>().fetch(db);
    let mut summary = Bucket::default();
    let (mut duration, mut timed) = (0_i128, 0_i64);
    let mut dims: [BTreeMap<String, Bucket>; 3] = Default::default();
    while let Some(e) = rows.try_next().await? {
        let (base, paid) = e.amounts.usage_costs(e.archived)?;
        let costs = (base, paid, e.amounts.account_cost(base, e.archived)?);
        if q.mismatch.is_none() || q.mismatch == e.mismatch {
            summary.add(&e.amounts, costs)?;
            if let Some(d) = e.duration_ms {
                duration += i128::from(d);
                timed += 1;
            }
        }
        for (dim, label) in dims.iter_mut().zip([
            e.endpoint.clone(),
            e.upstream.clone(),
            format!("{} -> {}", e.endpoint, e.upstream),
        ]) {
            dim.entry(label).or_default().add(&e.amounts, costs)?;
        }
    }
    let t = summary.total;
    let mut v = json!({"total_requests":t.requests,"total_input_tokens":t.input,"total_output_tokens":t.output,
        "total_cache_creation_tokens":t.create,"total_cache_read_tokens":t.read,"total_cache_tokens":t.create+t.read,
        "total_tokens":t.tokens,"total_cost":point_number(t.base,10),"total_actual_cost":point_number(t.paid,10),
        "total_account_cost":point_number(summary.account,14),"average_duration_ms":if timed==0{0.}else{duration as f64/timed as f64}});
    for (k, m) in ["endpoints", "upstream_endpoints", "endpoint_paths"]
        .into_iter()
        .zip(dims)
    {
        if m.is_empty() {
            continue;
        }
        let mut rows: Vec<_> = m.into_iter().collect();
        rows.sort_by_key(|(_, b)| Reverse(b.total.requests));
        v[k] = Value::Array(
            rows.into_iter()
                .map(|(label, b)| {
                    let mut v = b.row(false);
                    v["endpoint"] = json!(label);
                    v
                })
                .collect(),
        );
    }
    Ok(v)
}
