//! Transfer only the live confirmation namespace for consuming a reset card.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Duration, FixedOffset};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Number;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use uuid::Uuid;

const SCOPE: &str = "user.subscriptions.consume_reset_card";
type Stamp = DateTime<FixedOffset>;

#[derive(Deserialize, Serialize, PartialEq)]
struct Bucket {
    expires_at: Stamp,
    count: u64,
}
#[derive(Deserialize, Serialize, PartialEq)]
struct Summary {
    available_count: u64,
    expired_count: u64,
    consumed_count: u64,
    next_expiry_at: Option<Stamp>,
    expiry_breakdown: Vec<Bucket>,
}
// Never carry admin fields or nested user/group profiles out of a legacy blob.
#[derive(Deserialize, Serialize)]
struct Subscription {
    id: Uuid,
    user_id: Uuid,
    group_id: Uuid,
    status: String,
    starts_at: Stamp,
    expires_at: Stamp,
    created_at: Stamp,
    updated_at: Stamp,
    daily_window_start: Option<Stamp>,
    weekly_window_start: Stamp,
    monthly_window_start: Option<Stamp>,
    daily_usage_usd: Number,
    daily_usage_points: Number,
    weekly_usage_usd: Number,
    weekly_usage_points: Number,
    monthly_usage_usd: Number,
    monthly_usage_points: Number,
    reset_cards: Summary,
}
#[derive(Deserialize, Serialize)]
struct Receipt {
    subscription: Subscription,
    reset_at: Stamp,
    weekly_window_end: Stamp,
    reset_cards: Summary,
}
impl Receipt {
    fn checked(raw: &str, fingerprint: &str) -> Option<Self> {
        let r: Self = serde_json::from_str(raw).ok()?;
        let s = &r.subscription;
        let cards = &r.reset_cards;
        (s.status == "active"
            && cards == &s.reset_cards
            && cards.consumed_count > 0
            && cards
                .expiry_breakdown
                .iter()
                .try_fold(0u64, |a, b| a.checked_add(b.count))
                == Some(cards.available_count)
            && cards.next_expiry_at == cards.expiry_breakdown.first().map(|b| b.expires_at)
            && is_exact_zero(&s.weekly_usage_usd)
            && is_exact_zero(&s.weekly_usage_points)
            && (s.weekly_window_start - r.reset_at).abs() <= Duration::microseconds(1)
            && r.weekly_window_end - r.reset_at == Duration::days(7)
            && easyapi::reset_fingerprint(&s.user_id.to_string(), &s.id.to_string()) == fingerprint)
            .then_some(r)
    }
}
fn is_exact_zero(n: &Number) -> bool {
    // JSON numbers are syntactically validated. Never round very small nonzero usage to zero.
    n.as_str()
        .split(['e', 'E'])
        .next()
        .is_some_and(|m| m.bytes().all(|b| matches!(b, b'-' | b'.' | b'0')))
}
#[derive(Deserialize, Serialize)]
struct Frame {
    key: String,
    fingerprint: String,
    expires_us: i64,
    receipt: Option<Receipt>,
}
#[derive(Serialize)]
pub(super) struct Audit {
    pub(super) records: i64,
    pub(super) replayable: i64,
}
pub(super) fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Stage {
    pub(super) async fn collect_reset_keys(&mut self, pg: &mut PgConnection) -> Result<()> {
        let shape:Vec<(String,String,bool)>=sqlx::query_as("SELECT column_name::text,udt_name::text,is_nullable='YES' FROM information_schema.columns WHERE table_schema='public' AND table_name='idempotency_records'").fetch_all(&mut *pg).await?;
        for (name, ty, nullable) in [
            ("scope", "varchar", false),
            ("idempotency_key_hash", "varchar", false),
            ("request_fingerprint", "varchar", false),
            ("expires_at", "timestamptz", false),
            ("status", "varchar", false),
            ("response_status", "int4", true),
            ("response_body", "text", true),
        ] {
            ensure!(
                shape
                    .iter()
                    .any(|(n, t, b)| n == name && t == ty && *b == nullable),
                "unsupported reset confirmation schema"
            );
        }
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM public.idempotency_records WHERE scope=$1 AND expires_at>transaction_timestamp()").bind(SCOPE).fetch_one(&mut *pg).await?;
        let mut rows=sqlx::query_as::<_,(String,String,i64,Option<String>)>("SELECT idempotency_key_hash::text,request_fingerprint::text,(extract(epoch FROM expires_at)*1000000)::bigint, CASE WHEN status='succeeded' AND response_status=200 AND octet_length(response_body)<=65536 THEN response_body END FROM public.idempotency_records WHERE scope=$1 AND expires_at>transaction_timestamp() ORDER BY idempotency_key_hash COLLATE \"C\"").bind(SCOPE).fetch(pg);
        let mut n = 0;
        while let Some((key, fingerprint, expires_us, body)) = rows
            .try_next()
            .await
            .context("cannot read legacy confirmations")?
        {
            ensure!(
                digest(&key) && digest(&fingerprint),
                "invalid reset confirmation digest"
            );
            let receipt = body
                .as_deref()
                .and_then(|s| Receipt::checked(s, &fingerprint));
            self.write_frame(
                &format!("reset-replay:{n}"),
                &serde_json::to_vec(&Frame {
                    key,
                    fingerprint,
                    expires_us,
                    receipt,
                })?,
            )?;
            n += 1;
        }
        ensure!(n == count, "reset confirmation count mismatch");
        self.reset_keys = Some(n);
        Ok(())
    }
    pub(super) async fn install_reset_keys(&mut self, path: &Path) -> Result<Audit> {
        let records = self
            .reset_keys
            .take()
            .context("missing reset confirmation snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let same:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_reset_card_manifest WHERE singleton=1 AND source_id=?)").bind(&self.source).fetch_one(&mut *tx).await?;
        ensure!(same, "reset confirmation snapshot source mismatch");
        let mut replayable = 0;
        for n in 0..records {
            let f: Frame = serde_json::from_slice(&self.read_frame(&format!("reset-replay:{n}"))?)?;
            let mut body = None;
            if let Some(r) = f.receipt {
                let s = &r.subscription;
                let owned:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_subscriptions WHERE id=? AND user_id=? AND group_id=?)").bind(s.id.to_string()).bind(s.user_id.to_string()).bind(s.group_id.to_string()).fetch_one(&mut *tx).await?;
                if owned {
                    body = Some(serde_json::to_string(&r)?);
                    replayable += 1;
                }
            }
            sqlx::query("INSERT INTO reset_card_replays(key_hash,fingerprint,expires_us,response) VALUES(?,?,?,?)").bind(f.key).bind(f.fingerprint).bind(f.expires_us).bind(body).execute(&mut *tx).await.context("cannot install reset confirmation")?;
        }
        let actual: (i64, i64) =
            sqlx::query_as("SELECT count(*),count(response) FROM reset_card_replays")
                .fetch_one(&mut *tx)
                .await?;
        ensure!(
            actual == (records, replayable),
            "reset confirmation reconciliation mismatch"
        );
        sqlx::query("INSERT INTO legacy_reset_replay_manifest(singleton,source_id,records,replayable) VALUES(1,?,?,?)").bind(&self.source).bind(records).bind(replayable).execute(&mut *tx).await?;
        tx.commit().await?;
        db.close().await?;
        Ok(Audit {
            records,
            replayable,
        })
    }
}
