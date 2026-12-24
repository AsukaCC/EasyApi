use super::{Error, Result, rows::stamp, success, user_id};
use crate::{
    Store,
    usage_history::{ListParams, list_pagination},
    wallet::Amount,
};
use axum::{
    extract::{RawQuery, State},
    http::HeaderMap,
    response::Response,
};
use chrono::{DateTime, FixedOffset};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

pub(super) async fn list(
    State(store): State<Store>,
    RawQuery(raw): RawQuery,
    h: HeaderMap,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin().await?;
    Store::admin_on(&mut tx, &claims).await?;
    let params = ListParams::parse(raw.as_deref().unwrap_or(""));
    let query = Filter::parse(&params)?;
    let (page, size) = list_pagination(&params, 1000);
    let data = query.read(&mut tx, page, size.min(100)).await?;
    tx.commit().await?;
    Ok(success(data))
}

fn time(raw: &str, msg: &'static str) -> Result<Option<DateTime<FixedOffset>>> {
    if raw.is_empty() {
        return Ok(None);
    }
    let err = || Error::Protected("", msg);
    if raw.as_bytes().get(10) != Some(&b'T') || raw.ends_with('z') {
        return Err(err());
    }
    let value = DateTime::parse_from_rfc3339(raw).map_err(|_| err())?;
    if value.timestamp_subsec_nanos() >= 1_000_000_000 {
        return Err(err());
    }
    Ok(Some(value))
}

// lib/pq sends text timestamps; PostgreSQL rounds fractional seconds to its
// microsecond precision. Validate the original interval *before* conversion.
fn pg_micros(t: DateTime<FixedOffset>) -> i64 {
    let us = t.timestamp_micros();
    let sub = t.timestamp_subsec_nanos() % 1000;
    us + i64::from(sub > 500 || (sub == 500 && us % 2 != 0))
}

struct Filter<'a> {
    user: Option<String>,
    keyword: Option<String>,
    kind: &'a str,
    source_type: &'a str,
    direction: &'a str,
    start: Option<i64>,
    end: Option<i64>,
}

const DEBITS: &str = "SELECT d.public_id AS id,d.user_id,'debit' AS action,'api_usage' AS source_type,coalesce(m.video_meter->>'request_id',m.public_request_id,'') AS source_id,'' AS notes,d.created_at_us,1 AS snapshot_version,d.recharge_amount,d.bonus_amount,d.recharge_before,d.recharge_after,d.bonus_before,d.bonus_after FROM wallet_usage_debits d LEFT JOIN native_usage_history m ON m.key_id=d.key_id AND m.request_tag=d.request_tag AND m.user_id=d.user_id";
const RAW: &str = "(CASE k.kind WHEN 'bonus' THEN t.bonus_amount ELSE t.recharge_amount END)";

impl<'a> Filter<'a> {
    fn parse(p: &'a ListParams<'_>) -> Result<Self> {
        let kind = p.raw("point_type");
        let direction = p.raw("direction");
        if !matches!(kind, "" | "bonus" | "recharge") {
            return Err(Error::Protected("", "Invalid point_type"));
        }
        if !matches!(direction, "" | "increase" | "decrease") {
            return Err(Error::Protected("", "Invalid direction"));
        }
        let user = p
            .get("user_id")
            .filter(|id| !id.is_empty())
            .map(user_id)
            .transpose()?;
        let start = time(p.raw("start_time"), "Invalid start_time")?;
        let end = time(p.raw("end_time"), "Invalid end_time")?;
        if matches!((start,end),(Some(s),Some(e)) if e<=s) {
            return Err(Error::Protected("", "end_time must be after start_time"));
        }
        let term = p.raw("keyword").trim();
        let keyword = (!term.is_empty()).then(|| format!("(?i){}", regex::escape(term)));
        Ok(Self {
            user,
            kind,
            source_type: p.raw("source_type").trim(),
            direction,
            keyword,
            start: start.map(pg_micros),
            end: end.map(pg_micros),
        })
    }

    fn filtered<'q>(
        &'q self,
        select: &'static str,
        source: &'static str,
    ) -> QueryBuilder<'q, Sqlite> {
        let mut q = QueryBuilder::new(select);
        q.push(" FROM (").push(DEBITS).push(" UNION ALL SELECT * FROM ").push(source).push(" UNION ALL SELECT * FROM redeem_wallet_point_events UNION ALL SELECT * FROM local_bonus_point_events UNION ALL SELECT * FROM subscription_hold_point_events UNION ALL SELECT * FROM payment_recharge_point_events UNION ALL SELECT * FROM refund_hold_point_events UNION ALL SELECT * FROM affiliate_refund_point_events) t JOIN users u ON u.id=t.user_id CROSS JOIN (SELECT 'bonus' AS kind UNION ALL SELECT 'recharge') k WHERE ");
        // Filter zero buckets before counting and paging. Older events can store
        // 0 or 0.0 instead of 0.00000000. Avoid converting ledger amounts to REAL.
        q.push(RAW)
            .push(r" NOT REGEXP '^-?0+([.]0+)?([eE][+-]?[0-9]+)?$'");
        if let Some(id) = &self.user {
            q.push(" AND t.user_id=").push_bind(id);
        }
        if !self.kind.is_empty() {
            q.push(" AND k.kind=").push_bind(self.kind);
        }
        if !self.source_type.is_empty() {
            q.push(" AND t.source_type=").push_bind(self.source_type);
        }
        if !self.direction.is_empty() {
            q.push(" AND t.action<>'capture' AND substr(")
                .push(RAW)
                .push(",1,1)")
                .push(if self.direction == "increase" {
                    "<>'-'"
                } else {
                    "='-'"
                });
        }
        if let Some(k) = &self.keyword {
            q.push(" AND (u.email REGEXP ")
                .push_bind(k)
                .push(" OR u.username REGEXP ")
                .push_bind(k)
                .push(")");
        }
        if let Some(start) = self.start {
            q.push(" AND t.created_at_us>=").push_bind(start);
        }
        if let Some(end) = self.end {
            q.push(" AND t.created_at_us<").push_bind(end);
        }
        q
    }

    async fn read(&self, db: &mut SqliteConnection, page: i64, size: i64) -> Result<Value> {
        let mode:Option<i64>=sqlx::query_scalar("SELECT CASE WHEN i.native_dispatch AND h.singleton IS NULL AND w.singleton IS NULL AND p.singleton IS NULL THEN 1 WHEN NOT i.native_dispatch AND h.source_id=w.source_id AND w.source_id=p.source_id AND w.records=p.records THEN 0 END FROM installation i LEFT JOIN legacy_usage_manifest h USING(singleton) LEFT JOIN legacy_wallet_history_manifest w USING(singleton) LEFT JOIN legacy_point_manifest p USING(singleton) WHERE i.singleton=1").fetch_optional(&mut *db).await?.flatten();
        let source = match mode {
            Some(1) => "admin_wallet_point_events",
            Some(0) => "restored_wallet_point_events",
            _ => return Err(Error::PointHistoryData),
        };
        let total: i64 = self
            .filtered("SELECT count(*)", source)
            .build_query_scalar()
            .fetch_one(&mut *db)
            .await?;
        let mut q = self.filtered("SELECT t.*,u.email,u.username,k.kind", source);
        q.push(" ORDER BY t.created_at_us DESC,t.id DESC,k.kind ASC LIMIT ")
            .push_bind(size)
            .push(" OFFSET ")
            .push_bind((page - 1) * size);
        let entries = q.build_query_as::<Entry>().fetch_all(db).await?;
        let items = entries
            .into_iter()
            .map(Entry::dto)
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({"items":items,"total":total,"page":page,"page_size":size}))
    }
}

#[derive(sqlx::FromRow)]
struct Entry {
    id: String,
    user_id: String,
    email: String,
    username: String,
    kind: String,
    action: String,
    source_type: String,
    source_id: String,
    notes: String,
    created_at_us: i64,
    snapshot_version: i64,
    recharge_amount: String,
    bonus_amount: String,
    recharge_before: String,
    recharge_after: String,
    bonus_before: String,
    bonus_after: String,
}

impl Entry {
    fn dto(self) -> Result<Value> {
        let parse = |s: &str| Amount::from_decimal_text(s).ok_or(Error::PointHistoryData);
        let sum = |mut a: Amount, b: Amount| -> Result<Amount> {
            a.add(b).ok_or(Error::PointHistoryData)?;
            Ok(a)
        };
        let bonus = self.kind == "bonus";
        let raw = parse(if bonus {
            &self.bonus_amount
        } else {
            &self.recharge_amount
        })?;
        let zero = Amount::default();
        let delta = if self.action == "capture" { zero } else { raw };
        let frozen = match self.action.as_str() {
            "capture" => raw,
            "release" | "hold" => zero.stored_sub(raw).ok_or(Error::PointHistoryData)?,
            _ => zero,
        };
        let (rb, ra, bb, ba) = (
            parse(&self.recharge_before)?,
            parse(&self.recharge_after)?,
            parse(&self.bonus_before)?,
            parse(&self.bonus_after)?,
        );
        let (before, after) = if bonus { (bb, ba) } else { (rb, ra) };
        let (b, a) = if self.snapshot_version > 0 && sum(before, delta)? == after {
            (Some(sum(rb, bb)?.number()), Some(sum(ra, ba)?.number()))
        } else {
            (None, None)
        };
        Ok(
            json!({"id":format!("{}:{}",self.id,self.kind),"transaction_id":self.id,"user_id":self.user_id,"email":self.email,"username":self.username,"point_type":self.kind,"amount":delta.number(),"frozen_amount":frozen.number(),"balance_before":b,"balance_after":a,"action":self.action,"source_type":self.source_type,"source_id":self.source_id,"notes":self.notes,"created_at":stamp(self.created_at_us)?}),
        )
    }
}
