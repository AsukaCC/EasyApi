//! Spend columns share the source's positive actual-cost rows, not wallet or token totals.
pub(crate) mod snapshot;
use super::{Error, Result, Store, success};
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use crate::usage_history::{midnight, receipt_units, wall};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    response::Response,
};
use chrono::{DateTime, Days, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
pub(super) use snapshot::Snapshots;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Instant;

#[derive(Clone, Copy)]
pub(crate) struct Sort {
    today: bool,
    platform: Option<&'static str>,
}
impl Sort {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let (column, period) = raw.rsplit_once('_')?;
        Some(Self {
            today: match period {
                "today" => true,
                "total" => false,
                _ => return None,
            },
            platform: match column {
                "usage" => None,
                "usage_openai" => Some("openai"),
                "usage_anthropic" => Some("anthropic"),
                _ => return None,
            },
        })
    }
}

struct Window {
    today: i64,
    start: i64,
    end: i64,
}
impl Window {
    fn at(now: DateTime<Utc>, zone: Tz) -> Self {
        let local = now.with_timezone(&zone).naive_local();
        Self {
            today: midnight(local.date(), zone),
            start: wall(local - Days::new(30), zone),
            end: now.timestamp_micros(),
        }
    }
    fn now(zone: Tz) -> Self {
        Self::at(std::time::SystemTime::now().into(), zone)
    }
}

// Old snapshots have no account-platform evidence. NULL is distinct from a verified
// empty platform, which counts towards the total but has no by_platform bucket.
async fn visit(
    db: &mut SqliteConnection,
    history: &'static str,
    ids: &[String],
    start: i64,
    platform: bool,
    mut add: impl FnMut(String, Option<String>, i64, i128) -> Result<()>,
) -> Result<()> {
    let legacy = history == "legacy_usage_history";
    let mut q = QueryBuilder::<Sqlite>::new("SELECT m.user_id,m.measured_us,m.actual_cost,");
    if platform {
        let account = if legacy {
            "m.source_account_platform"
        } else {
            "a.platform"
        };
        q.push("CASE WHEN g.platform='composite' THEN ")
            .push(account)
            .push(" ELSE coalesce(nullif(g.platform,''),")
            .push(account)
            .push(") END");
    } else {
        q.push("''");
    }
    q.push(" FROM ").push(history).push(" m");
    if platform {
        q.push(" LEFT JOIN groups g ON g.id=m.group_id");
        if !legacy {
            q.push(" LEFT JOIN upstream_accounts a ON a.id=m.account_id");
        }
    }
    q.push(" WHERE m.measured_us>=")
        .push_bind(start)
        .push(" AND m.user_id IN (SELECT value FROM json_each(")
        .push_bind(json!(ids).to_string())
        .push("))");
    let mut rows = q
        .build_query_as::<(String, i64, String, Option<String>)>()
        .fetch(db);
    while let Some((id, ts, raw, name)) = rows.try_next().await? {
        let cost = receipt_units(&raw, legacy).ok_or(Error::Data)?;
        if cost == 0 {
            continue;
        }
        if platform && legacy && name.is_none() {
            return Err(Error::Data);
        }
        add(id, name.filter(|s| !s.is_empty()), ts, cost)?;
    }
    Ok(())
}

pub(crate) async fn sort_ids(
    db: &mut SqliteConnection,
    history: &'static str,
    ids: &mut [String],
    sort: Sort,
    ascending: bool,
    zone: Tz,
) -> Result<()> {
    let w = Window::now(zone);
    let mut costs = HashMap::<String, i128>::new();
    visit(
        db,
        history,
        ids,
        if sort.today { w.today } else { w.start },
        sort.platform.is_some(),
        |id, name, _, cost| {
            if sort
                .platform
                .is_none_or(|p| name.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(p)))
            {
                let entry = costs.entry(id).or_default();
                *entry = entry.checked_add(cost).ok_or(Error::Data)?;
            }
            Ok(())
        },
    )
    .await?;
    ids.sort_unstable_by(|a, b| {
        let key = |id: &str| costs.get(id).copied().unwrap_or_default();
        let ord = key(a).cmp(&key(b)).then_with(|| a.cmp(b));
        if ascending { ord } else { ord.reverse() }
    });
    Ok(())
}

#[derive(Default)]
struct Amounts {
    today: i128,
    total: i128,
}
impl Amounts {
    fn add(&mut self, w: &Window, ts: i64, cost: i128) -> Result<()> {
        if ts >= w.today {
            self.today = self.today.checked_add(cost).ok_or(Error::Data)?;
        }
        // Unlike list sorting, the batch query sets an exclusive upper bound on total only.
        if (w.start..w.end).contains(&ts) {
            self.total = self.total.checked_add(cost).ok_or(Error::Data)?;
        }
        Ok(())
    }
    fn json(&self) -> Value {
        use crate::groups::point_number;
        json!({"today_actual_cost":point_number(self.today,10),"total_actual_cost":point_number(self.total,10)})
    }
}

async fn stats(
    db: &mut SqliteConnection,
    history: &'static str,
    ids: Vec<String>,
    w: &Window,
) -> Result<Value> {
    let mut stats = BTreeMap::<String, (Amounts, BTreeMap<String, Amounts>)>::new();
    visit(
        db,
        history,
        &ids,
        w.start.min(w.today),
        true,
        |id, name, ts, cost| {
            let (all, platforms) = stats.entry(id).or_default();
            all.add(w, ts, cost)?;
            if let Some(name) = name {
                platforms.entry(name).or_default().add(w, ts, cost)?;
            }
            Ok(())
        },
    )
    .await?;
    let mut values = serde_json::Map::new();
    for id in ids {
        let (all, platforms) = stats.remove(&id).unwrap_or_default();
        let mut value = all.json();
        value["user_id"] = json!(id);
        if !platforms.is_empty() {
            value["by_platform"] = Value::Array(
                platforms
                    .into_iter()
                    .map(|(name, amounts)| {
                        let mut v = amounts.json();
                        v["platform"] = json!(name);
                        v
                    })
                    .collect(),
            );
        }
        values.insert(id, value);
    }
    Ok(json!({"stats":values}))
}

#[derive(Deserialize)]
pub(super) struct Batch {
    user_ids: Vec<Option<String>>,
}
pub(super) async fn batch(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Json<Batch>, JsonRejection>,
    zone: Tz,
    cache: Snapshots,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    actor
        .actor_on(&mut tx, ScopedPermission::DashboardRead)
        .await?;
    let ids: BTreeSet<_> = body
        .map_err(|_| Error::Protected("", "Invalid request"))?
        .0
        .user_ids
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    if ids.is_empty() {
        return Ok(success(json!({"stats":{}})));
    }
    // PG rejects the whole uuid[] on a bad element. Keep the original keys:
    // the Go repository assigns totals only when canonical DB text matches the response map.
    if ids
        .iter()
        .any(|id| crate::store::storage_uuid(id).is_none())
    {
        return Err(Error::BatchUsageRead);
    }
    let source = super::repo::history_source(&mut tx).await?;
    let window = Window::now(zone);
    let ids: Vec<_> = ids.into_iter().collect();
    let key = snapshot::key(window.today, &ids);
    if let Some(bytes) = cache.get(key, Instant::now()) {
        tx.commit().await?;
        return Ok(snapshot::response(bytes, "hit"));
    }
    let data = stats(&mut tx, source, ids, &window).await?;
    tx.commit().await?;
    let bytes = axum::body::Bytes::from(
        serde_json::to_vec(&super::success_payload(data)).map_err(|_| Error::Data)?,
    );
    cache.insert(key, bytes.clone(), Instant::now());
    Ok(snapshot::response(bytes, "miss"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_window_through_dst_and_asymmetric_upper_bound() {
        let instant = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().to_utc();
        let w = Window::at(
            instant("2026-03-20T16:00:00Z"),
            chrono_tz::America::New_York,
        );
        assert_eq!(w.start, instant("2026-02-18T17:00:00Z").timestamp_micros());
        assert_eq!(w.today, instant("2026-03-20T04:00:00Z").timestamp_micros());
        let mut a = Amounts::default();
        for (ts, n) in [
            (w.start - 1, 1),
            (w.start, 2),
            (w.today - 1, 4),
            (w.today, 8),
            (w.end - 1, 16),
            (w.end, 32),
        ] {
            assert!(a.add(&w, ts, n).is_ok());
        }
        assert_eq!((a.today, a.total), (56, 30));
    }
}
