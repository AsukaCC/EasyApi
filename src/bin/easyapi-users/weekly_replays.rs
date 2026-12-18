//! Import JWT-admin batch confirmations from the same PG snapshot as the cards.
use super::{
    archive::open_copy,
    reset_replays::{Audit, digest},
    stage::Stage,
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use std::{collections::HashSet, path::Path};

#[derive(Clone, Copy)]
pub(super) enum Operation {
    Weekly,
    Issue,
    Extend,
    BulkAction,
}
impl Operation {
    fn prefix(self) -> &'static str {
        match self {
            Self::Weekly => "admin_weekly",
            Self::Issue => "admin_issue",
            Self::Extend => "admin_extend",
            Self::BulkAction => "admin_bulk_action",
        }
    }
    fn scope(self) -> &'static str {
        match self {
            Self::Weekly => "admin.subscriptions.reset_weekly",
            Self::Issue => "admin.subscriptions.issue_reset_cards",
            Self::Extend => "admin.subscriptions.extend",
            Self::BulkAction => "admin.subscriptions.bulk-action",
        }
    }
}
#[derive(Serialize, Deserialize)]
struct Frame {
    key: String,
    fp: String,
    expires: i64,
    receipt: Option<Value>,
}

fn receipt(text: &str, op: Operation) -> Option<Value> {
    let v: Value = serde_json::from_str(text).ok()?;
    if matches!(op, Operation::BulkAction) {
        return bulk_receipt(&v);
    }
    if matches!(op, Operation::Extend) {
        return super::extend_receipt::parse(&v);
    }
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut ok = 0;
    let mut total = 0u64;
    for row in v["items"].as_array()? {
        let id = row["subscription_id"].as_str()?;
        uuid::Uuid::parse_str(id).ok()?;
        if !seen.insert(id) {
            return None;
        }
        let item = if row["success"].as_bool()? {
            ok += 1;
            if matches!(op, Operation::Issue) {
                let n = row["issued_count"].as_u64()?;
                if n > 1000 {
                    return None;
                }
                total += n;
                json!({"subscription_id":id,"success":true,"issued_count":n})
            } else {
                let start = row["reset_at"].as_str()?;
                let end = row["weekly_window_end"].as_str()?;
                if chrono::DateTime::parse_from_rfc3339(end).ok()?
                    - chrono::DateTime::parse_from_rfc3339(start).ok()?
                    != chrono::Duration::days(7)
                {
                    return None;
                }
                json!({"subscription_id":id,"success":true,"reset_at":start,"weekly_window_end":end})
            }
        } else {
            let reason = row["error_code"].as_str()?;
            let (code, msg) = match reason {
                "SUBSCRIPTION_NOT_FOUND" => (404, "subscription not found"),
                "SUBSCRIPTION_INACTIVE" if matches!(op, Operation::Weekly) => {
                    (403, "subscription is not active")
                }
                "RESET_CARD_FORBIDDEN" => (403, "reset card cannot be used for this subscription"),
                "WEEKLY_LIMIT_NOT_CONFIGURED" if matches!(op, Operation::Weekly) => {
                    (400, "subscription group has no weekly limit configured")
                }
                "RESET_CARD_SERVICE_UNAVAILABLE" => (500, "reset card service is unavailable"),
                _ => return None,
            };
            // Never copy arbitrary PostgreSQL errors or unrelated fields into the panel database.
            let mut v = json!({"subscription_id":id,"success":false,"error_code":reason,"error":format!("error: code={code} reason=\"{reason}\" message=\"{msg}\" metadata=map[]")});
            if matches!(op, Operation::Issue) {
                if row["issued_count"].as_u64()? != 0 {
                    return None;
                }
                v["issued_count"] = json!(0);
            }
            v
        };
        items.push(item);
    }
    let failed = items.len() - ok;
    let mut result = (ok == v["success_count"].as_u64()? as usize
        && failed == v["failed_count"].as_u64()? as usize
        && !items.is_empty())
    .then(|| json!({"items":items,"success_count":ok,"failed_count":failed}))?;
    if matches!(op, Operation::Issue) {
        if total != v["total_issued"].as_u64()? {
            return None;
        }
        result["total_issued"] = json!(total);
    }
    Some(result)
}

fn bulk_receipt(data: &Value) -> Option<Value> {
    let rows = data["results"].as_array()?;
    if !(1..=100).contains(&rows.len()) {
        return None;
    }
    let mut results = Vec::with_capacity(rows.len());
    let mut seen = HashSet::with_capacity(rows.len());
    let mut count = 0;
    for row in rows {
        let id = row["subscription_id"].as_str()?;
        // Imported strings are untrusted. Unknown IDs/messages keep the confirmation reserved.
        uuid::Uuid::parse_str(id).ok()?;
        if !seen.insert(id) {
            return None;
        }
        let success = row["success"].as_bool()?;
        let mut v = json!({"subscription_id":id,"success":success});
        if success {
            if row.get("error").is_some() {
                return None;
            }
            count += 1;
        } else {
            let err = row["error"].as_str()?;
            if !matches!(
                err,
                "subscription not found"
                    | "group not found"
                    | "cannot shorten an expired subscription"
                    | "adjustment would result in expired subscription (remaining days must be > 0)"
                    | "subscription already exists for this user and group"
                    | "subscription is not revoked"
                    | "context deadline exceeded"
                    | "context canceled"
                    | "internal error"
            ) {
                return None;
            }
            v["error"] = json!(err);
        }
        results.push(v);
    }
    let failed = rows.len() - count;
    (data["success_count"].as_u64()? == count as u64
        && data["failed_count"].as_u64()? == failed as u64)
        .then(|| json!({"success_count":count,"failed_count":failed,"results":results}))
}

impl Stage {
    pub(super) async fn collect_batch_keys(
        &mut self,
        pg: &mut PgConnection,
        op: Operation,
    ) -> Result<()> {
        // Column types and nullability are checked by collect_reset_keys before this query.
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM public.idempotency_records WHERE scope=$1 AND expires_at>transaction_timestamp()").bind(op.scope()).fetch_one(&mut *pg).await?;
        let mut rows=sqlx::query_as::<_,(String,String,i64,Option<String>)>("SELECT idempotency_key_hash::text,request_fingerprint::text,(extract(epoch FROM expires_at)*1000000)::bigint,CASE WHEN status='succeeded' AND response_status=200 AND octet_length(response_body)<=65536 THEN response_body END FROM public.idempotency_records WHERE scope=$1 AND expires_at>transaction_timestamp() ORDER BY idempotency_key_hash COLLATE \"C\"").bind(op.scope()).fetch(pg);
        let mut n = 0;
        while let Some((key, fp, expires, body)) = rows.try_next().await? {
            ensure!(
                digest(&key) && digest(&fp),
                "invalid admin batch confirmation digest"
            );
            self.write_frame(
                &format!("{}-replay:{n}", op.prefix()),
                &serde_json::to_vec(&Frame {
                    key,
                    fp,
                    expires,
                    receipt: body.as_deref().and_then(|s| receipt(s, op)),
                })?,
            )?;
            n += 1;
        }
        ensure!(n == count, "admin batch confirmation count mismatch");
        *match op {
            Operation::Weekly => &mut self.weekly_keys,
            Operation::Issue => &mut self.issue_keys,
            Operation::Extend => &mut self.extend_keys,
            Operation::BulkAction => &mut self.bulk_action_keys,
        } = Some(n);
        Ok(())
    }
    pub(super) async fn install_batch_keys(&mut self, path: &Path, op: Operation) -> Result<Audit> {
        let prefix = op.prefix();
        let records = match op {
            Operation::Weekly => &mut self.weekly_keys,
            Operation::Issue => &mut self.issue_keys,
            Operation::Extend => &mut self.extend_keys,
            Operation::BulkAction => &mut self.bulk_action_keys,
        }
        .take()
        .context("missing admin batch confirmation snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let same: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legacy_reset_card_manifest WHERE source_id=?)",
        )
        .bind(&self.source)
        .fetch_one(&mut *tx)
        .await?;
        ensure!(same, "admin batch confirmation source mismatch");
        let mut replayable = 0;
        let (column, insert) = if matches!(op, Operation::Extend) {
            ("response","INSERT INTO admin_extend_requests(key_hash,fingerprint,expires_us,response) VALUES(?,?,?,?)".into())
        } else {
            (
                "receipt",
                format!(
                    "INSERT INTO {prefix}_requests(key_hash,fingerprint,expires_us,imported,receipt) VALUES(?,?,?,1,?)"
                ),
            )
        };
        for n in 0..records {
            let f: Frame =
                serde_json::from_slice(&self.read_frame(&format!("{prefix}-replay:{n}"))?)?;
            let receipt = match (op, f.receipt) {
                (Operation::Extend, Some(r)) => easyapi::checked_extend_receipt(&mut tx, r).await?,
                (_, r) => r,
            };
            replayable += i64::from(receipt.is_some());
            sqlx::query(&insert)
                .bind(f.key)
                .bind(f.fp)
                .bind(f.expires)
                .bind(receipt.map(|r| r.to_string()))
                .execute(&mut *tx)
                .await?;
        }
        ensure!(
            sqlx::query_as::<_, (i64, i64)>(&format!(
                "SELECT count(*),count({column}) FROM {prefix}_requests"
            ))
            .fetch_one(&mut *tx)
            .await?
                == (records, replayable),
            "admin batch confirmation reconciliation mismatch"
        );
        sqlx::query(&format!(
            "INSERT INTO legacy_{prefix}_manifest(singleton,source_id,records,replayable) VALUES(1,?,?,?)"
        ))
        .bind(&self.source)
        .bind(records)
        .bind(replayable)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        db.close().await?;
        Ok(Audit {
            records,
            replayable,
        })
    }
}
