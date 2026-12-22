use super::{Period, periods, refresh, week_start};
use crate::{
    Store,
    accounts::weekly::{Projection, Sample},
    usage_history::{
        Error, Result,
        admin::repo::source,
        filters::{Params, pagination},
        ok,
    },
};
use axum::{
    extract::{RawQuery, State},
    http::HeaderMap,
    response::Response,
};
use chrono::{DateTime, Days, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, SqliteConnection};
use std::{cmp::Ordering, collections::BTreeMap};

const PERIOD_KEYS: [&str; 4] = ["period_7d", "period_30d", "lifetime", "week"];

enum Sort<'a> {
    Created,
    Expiry,
    Quota,
    Metric(usize, &'a str),
}
impl<'a> Sort<'a> {
    fn parse(key: &'a str) -> Result<Self> {
        match key {
            "created_at" => Ok(Self::Created),
            "expires_at" => Ok(Self::Expiry),
            "quota_7d_utilization" => Ok(Self::Quota),
            _ => {
                let (prefix, metric) =
                    key.rsplit_once('_')
                        .ok_or(Error::Http(400, "", "Invalid sort_by"))?;
                let index = PERIOD_KEYS
                    .iter()
                    .position(|key| *key == prefix)
                    .ok_or(Error::Http(400, "", "Invalid sort_by"))?;
                match metric {
                    "revenue" | "cost" | "tokens" => Ok(Self::Metric(index, metric)),
                    _ => Err(Error::Http(400, "", "Invalid sort_by")),
                }
            }
        }
    }
    fn compare(&self, a: &Row, b: &Row, desc: bool) -> Ordering {
        fn ordered<T: Ord>(a: Option<T>, b: Option<T>, desc: bool) -> Ordering {
            match (a, b) {
                (Some(a), Some(b)) => {
                    if desc {
                        b.cmp(&a)
                    } else {
                        a.cmp(&b)
                    }
                }
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                _ => Ordering::Equal,
            }
        }
        let metric = |r: &Row, i: usize, m: &str| {
            let p = r.periods[i];
            match m {
                "revenue" => p.revenue,
                "cost" => p.cost,
                _ => i128::from(p.tokens),
            }
        };
        let order = match self {
            Self::Created => ordered(Some(a.created), Some(b.created), desc),
            Self::Expiry => ordered(a.account.expires_at, b.account.expires_at, desc),
            Self::Quota => ordered(a.rank.map(f64::to_bits), b.rank.map(f64::to_bits), desc),
            Self::Metric(i, m) => ordered(Some(metric(a, *i, m)), Some(metric(b, *i, m)), desc),
        };
        order
            .then_with(|| a.account.name.cmp(&b.account.name))
            .then_with(|| a.account.id.cmp(&b.account.id))
    }
}

#[derive(sqlx::FromRow)]
struct Account {
    id: String,
    name: String,
    platform: String,
    subscription_tier: String,
    status: String,
    created_at: String,
    created_us: Option<i64>,
    expires_at: Option<i64>,
    quota_projection: Option<String>,
    used_percent: Option<f64>,
    reset_us: Option<i64>,
    observed_us: Option<i64>,
}

struct Row {
    account: Account,
    created: DateTime<chrono::FixedOffset>,
    periods: [Period; PERIOD_KEYS.len()],
    rank: Option<f64>,
    sample: Option<Sample>,
}
impl Row {
    fn json(self, selected: Option<usize>) -> Value {
        let a = self.account;
        let mut quota = json!({"known":false,"used_percent":0,"remaining_percent":0});
        if let Some(s) = self.sample {
            quota = json!({"known":true,"used_percent":s.pct,"remaining_percent":100.0-s.pct,"source":s.source});
            for (field, ts) in [("reset_at", s.reset), ("observed_at", s.observed)] {
                if let Some(t) = ts.and_then(DateTime::from_timestamp_micros) {
                    quota[field] = json!(t);
                }
            }
        }
        let mut row = json!({"id":a.id,"name":a.name,"platform":a.platform,"subscription_tier":a.subscription_tier,
            "status":a.status,"created_at":a.created_at,"quota_7d":quota});
        for (index, key) in PERIOD_KEYS.iter().enumerate() {
            // Clients without a period filter expect the original three fields.
            if selected.map_or(*key != "week", |period| period == index) {
                row[*key] = self.periods[index].json();
            }
        }
        if let Some(t) = a.expires_at {
            row["expires_at"] = json!(t);
        }
        row
    }
}

async fn candidates(
    db: &mut SqliteConnection,
    p: &Params<'_>,
) -> Result<Vec<Account>> {
    let mut q=QueryBuilder::new("SELECT a.id,a.name,a.platform,d.subscription_tier,d.status,d.created_at,d.expires_at,
       c.created_us,d.quota_projection,o.used_percent,o.reset_us,o.observed_us FROM upstream_accounts a
       LEFT JOIN bound_account_creation_times c ON c.account_id=a.id
       JOIN upstream_account_data d ON d.account_id=a.id
       LEFT JOIN account_weekly_observation o ON o.account_id=a.id WHERE a.deleted_at IS NULL");
    let platform = p.raw("platform").trim();
    if !platform.is_empty() {
        q.push(" AND a.platform=").push_bind(platform);
    }
    let tier = p.raw("subscription_tier").trim();
    if !tier.is_empty() {
        q.push(" AND d.subscription_tier=")
            .push_bind(if tier == "__unrecognized__" { "" } else { tier });
    }
    let search = p.raw("search").trim();
    if !search.is_empty() {
        let end = search.floor_char_boundary(search.len().min(100));
        let pattern = format!("%{}%", &search[..end]);
        q.push(" AND (a.name LIKE ")
            .push_bind(pattern.clone())
            .push(" ESCAPE '\\' OR a.id LIKE ")
            .push_bind(pattern)
            .push(" ESCAPE '\\')");
    }
    Ok(q.build_query_as().fetch_all(db).await?)
}

async fn read(db: &mut SqliteConnection, p: &Params<'_>, zone: Tz) -> Result<Value> {
    let (page, size) = pagination(p, 1000);
    if size > 100 {
        return Err(Error::Http(400, "", "Invalid page_size"));
    }
    let selected = match p.raw("period").trim() {
        "" => None,
        period => Some(
            PERIOD_KEYS
                .iter()
                .position(|key| *key == period)
                .ok_or(Error::Http(400, "", "Invalid period"))?,
        ),
    };
    let sort = Sort::parse(p.get("sort_by").unwrap_or("created_at").trim())?;
    if let (Some(period), Sort::Metric(index, _)) = (selected, &sort)
        && period != *index
    {
        return Err(Error::Http(400, "", "Sort metric does not match period"));
    }
    let desc = match p
        .get("sort_order")
        .unwrap_or("desc")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "asc" => false,
        "desc" => true,
        _ => return Err(Error::Http(400, "", "Invalid sort_order")),
    };
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let today = now.with_timezone(&zone).date_naive();
    let tomorrow = today + Days::new(1);
    let accounts = candidates(db, p).await?;
    let total = accounts.len() as i64;
    let pages = ((total + size - 1) / size).max(1);
    let mut result = json!({"total":total,"pages":pages,"page":page,"page_size":size,"items":[]});
    if accounts.is_empty() {
        return Ok(result);
    }
    let archive = source(db).await?;
    let mut rows = Vec::with_capacity(accounts.len());
    for mut account in accounts {
        let created = super::creation_time(&account.created_at, account.created_us)?;
        if account.created_us.is_some() {
            account.created_at = created.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
        }
        let birth = created.with_timezone(&zone).date_naive();
        let mut starts = [
            today - Days::new(6),
            today - Days::new(29),
            birth,
            week_start(today),
        ];
        let first = if let Some(index) = selected {
            let start = starts[index];
            starts.fill(tomorrow);
            starts[index] = start;
            start
        } else {
            birth.min(starts[1])
        };
        refresh(
            db,
            &account.id,
            &account.name,
            zone,
            first,
            tomorrow,
            archive,
        )
        .await?;
        let amounts = periods(
            db,
            &account.id,
            first..tomorrow,
            tomorrow,
            starts,
            &mut BTreeMap::new(),
        )
        .await?;
        let projection: Projection =
            serde_json::from_str(account.quota_projection.as_deref().ok_or(Error::Storage)?)
                .map_err(|_| Error::Storage)?;
        let rank = account.used_percent.or(projection.profit_sort_percent);
        let sample = account
            .used_percent
            .map(|pct| Sample {
                pct,
                observed: account.observed_us,
                reset: account.reset_us,
                source: "anthropic_passive".into(),
            })
            .into_iter()
            .chain(projection.samples)
            .find(|s| s.fresh(now.timestamp_micros()));
        rows.push(Row {
            account,
            created,
            periods: amounts,
            rank,
            sample,
        });
    }
    rows.sort_by(|a, b| sort.compare(a, b, desc));
    result["items"] = Value::Array(
        rows.into_iter()
            .skip(((page - 1) * size) as usize)
            .take(size as usize)
            .map(|row| row.json(selected))
            .collect(),
    );
    Ok(result)
}

pub(in crate::usage_history::admin) async fn handle(
    State((store, zone)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    h: HeaderMap,
) -> Result<Response> {
    let who = store.admin_claims(&h)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &who).await?;
    let result = read(&mut tx, &Params::parse(raw.as_deref().unwrap_or("")), zone).await?;
    tx.commit().await?;
    Ok(ok(result))
}
