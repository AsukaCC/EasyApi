use super::{
    Error, Result,
    filters::{Filters, Params, boolean},
    repo::{cost_e10, scope},
};
use crate::groups::point_number;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::{cmp::Reverse, collections::BTreeMap, time::SystemTime};

pub(super) struct Options<'a> {
    snapshot: bool,
    granularity: &'a str,
    trend: bool,
    models: bool,
    groups: bool,
}
impl<'a> Options<'a> {
    pub fn parse(p: &'a Params<'_>, view: super::View) -> Result<Self> {
        let snapshot = matches!(view, super::View::Snapshot);
        if matches!(view, super::View::Trend) {
            return Ok(Self {
                snapshot,
                granularity: p.get("granularity").unwrap_or("day"),
                trend: true,
                models: false,
                groups: false,
            });
        }
        let flag = |k, default, error| {
            if p.raw(k).trim().is_empty() {
                Ok(default)
            } else {
                boolean(p.raw(k), error)
            }
        };
        if !snapshot && !matches!(p.raw("model_source").trim(), "" | "requested") {
            return Err(Error::Http(
                400,
                "",
                "Invalid model_source, user usage only supports requested",
            ));
        }
        Ok(Self {
            snapshot,
            granularity: if p.raw("granularity").trim() == "hour" {
                "hour"
            } else {
                "day"
            },
            trend: snapshot
                && flag(
                    "include_trend",
                    true,
                    "Invalid include_trend value, use true or false",
                )?,
            models: !snapshot
                || flag(
                    "include_model_stats",
                    true,
                    "Invalid include_model_stats value, use true or false",
                )?,
            groups: snapshot
                && flag(
                    "include_group_stats",
                    false,
                    "Invalid include_group_stats value, use true or false",
                )?,
        })
    }
}

#[derive(Default)]
pub(super) struct Total {
    pub requests: i64,
    pub input: i64,
    pub output: i64,
    pub create: i64,
    pub read: i64,
    pub tokens: i64,
    pub base: i128,
    pub paid: i128,
}
impl Total {
    pub fn add(&mut self, [i, o, c, r]: [i64; 4], b: i128, p: i128) -> Result<()> {
        self.requests += 1;
        self.input = self.input.checked_add(i).ok_or(Error::Storage)?;
        self.output = self.output.checked_add(o).ok_or(Error::Storage)?;
        self.create = self.create.checked_add(c).ok_or(Error::Storage)?;
        self.read = self.read.checked_add(r).ok_or(Error::Storage)?;
        self.tokens = [self.input, self.output, self.create, self.read]
            .into_iter()
            .try_fold(0_i64, i64::checked_add)
            .ok_or(Error::Storage)?;
        self.base = self.base.checked_add(b).ok_or(Error::Storage)?;
        self.paid = self.paid.checked_add(p).ok_or(Error::Storage)?;
        Ok(())
    }
    pub fn row(&self, tokens: bool) -> Value {
        let mut v = json!({"requests":self.requests,"total_tokens":self.tokens,"cost":point_number(self.base,10),"actual_cost":point_number(self.paid,10)});
        if tokens {
            v["input_tokens"] = json!(self.input);
            v["output_tokens"] = json!(self.output);
            v["cache_creation_tokens"] = json!(self.create);
            v["cache_read_tokens"] = json!(self.read);
        }
        v
    }
}
fn ranked<K: Ord>(m: BTreeMap<K, Total>) -> Vec<(K, Total)> {
    let mut v: Vec<_> = m.into_iter().collect();
    // Stable sort preserves label/ID order where token counts tie.
    v.sort_by_key(|(_, t)| Reverse(t.tokens));
    v
}
pub(super) async fn daily_totals(
    db: &mut SqliteConnection,
    owner: &str,
    filters: &Filters,
    site: Tz,
) -> Result<BTreeMap<chrono::NaiveDate, Total>> {
    let mut query = scope(
        "SELECT m.measured_us,m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,m.archived",
        "",
        owner,
        filters,
        false,
    );
    let mut rows = query
        .build_query_as::<(i64, i64, i64, i64, i64, String, String, bool)>()
        .fetch(db);
    let mut daily = BTreeMap::<_, Total>::new();
    while let Some((us, input, output, create, read, base, actual, archive)) =
        rows.try_next().await?
    {
        let date = DateTime::from_timestamp_micros(us)
            .ok_or(Error::Storage)?
            .with_timezone(&site)
            .date_naive();
        daily.entry(date).or_default().add(
            [input, output, create, read],
            cost_e10(&base, archive)?,
            cost_e10(&actual, archive)?,
        )?;
    }
    Ok(daily)
}
pub(super) async fn read(
    db: &mut SqliteConnection,
    owner: &str,
    f: &Filters,
    site: Tz,
    opts: Options<'_>,
) -> Result<Value> {
    let timestamp = |us| DateTime::from_timestamp_micros(us).ok_or(Error::Storage);
    let start = timestamp(f.start.ok_or(Error::Storage)?)?;
    let end = timestamp(f.end.ok_or(Error::Storage)?)? - Duration::hours(24);
    let mut v = json!({"start_date":start.with_timezone(&f.zone).date_naive().to_string(),"end_date":end.with_timezone(&f.zone).date_naive().to_string()});
    if opts.snapshot || opts.trend {
        v["granularity"] = json!(opts.granularity);
    }
    if opts.snapshot {
        v["generated_at"] = json!(
            DateTime::<Utc>::from(SystemTime::now()).to_rfc3339_opts(SecondsFormat::Secs, true)
        );
    }
    if !(opts.trend || opts.models || opts.groups) {
        return Ok(v);
    }
    let mut q = scope(
        "SELECT m.measured_us,m.requested_model,coalesce(m.group_id,''),coalesce(g.name,''),m.input_tokens,m.output_tokens,m.cache_create,m.cache_read,m.base_cost,m.actual_cost,m.archived",
        " LEFT JOIN groups g ON g.id=m.group_id",
        owner,
        f,
        false,
    );
    let mut rows = q
        .build_query_as::<(
            i64,
            String,
            String,
            String,
            i64,
            i64,
            i64,
            i64,
            String,
            String,
            bool,
        )>()
        .fetch(db);
    let (mut trend, mut models, mut groups) = (
        BTreeMap::<_, Total>::new(),
        BTreeMap::<_, Total>::new(),
        BTreeMap::<_, Total>::new(),
    );
    while let Some((us, model, group, name, i, o, c, r, b, p, archive)) = rows.try_next().await? {
        let b = cost_e10(&b, archive)?;
        let p = cost_e10(&p, archive)?;
        if opts.trend {
            // PostgreSQL TO_CHAR uses the site/DB timezone, not the caller's date filter zone.
            let bucket = timestamp(us)?
                .with_timezone(&site)
                .format(match opts.granularity {
                    "hour" => "%Y-%m-%d %H:00",
                    "week" => "%G-%V",
                    "month" => "%Y-%m",
                    _ => "%Y-%m-%d",
                })
                .to_string();
            trend.entry(bucket).or_default().add([i, o, c, r], b, p)?;
        }
        if opts.models {
            models.entry(model).or_default().add([i, o, c, r], b, p)?;
        }
        if opts.groups {
            groups
                .entry((group, name))
                .or_default()
                .add([i, o, c, r], b, p)?;
        }
    }
    if opts.trend {
        v["trend"] = Value::Array(
            trend
                .into_iter()
                .map(|(date, t)| {
                    let mut r = t.row(true);
                    r["date"] = json!(date);
                    r
                })
                .collect(),
        );
    }
    if opts.models {
        v["models"] = Value::Array(
            ranked(models)
                .into_iter()
                .map(|(model, t)| {
                    let mut r = t.row(true);
                    r["model"] = json!(model);
                    r
                })
                .collect(),
        );
    }
    if opts.groups {
        v["groups"] = Value::Array(
            ranked(groups)
                .into_iter()
                .map(|((id, name), t)| {
                    let mut r = t.row(false);
                    r["group_id"] = json!(id);
                    r["group_name"] = json!(name);
                    r
                })
                .collect(),
        );
    }
    Ok(v)
}
