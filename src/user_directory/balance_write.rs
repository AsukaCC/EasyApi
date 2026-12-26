//! Administrative adjustment requests are independent of gateway usage receipts.
mod ledger;
mod legacy;
pub(crate) mod payment_edit;
mod policy;
pub(super) use policy::{payment_config, read_config};

use super::{Error, Result, detail, success, user_id};
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use crate::{Store, decimal::Decimal, wallet::Amount};
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
};
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

#[derive(Deserialize)]
pub(super) struct Request {
    balance: Number,
    operation: String,
    balance_type: Option<String>,
    bonus_validity_days: Option<i64>,
    notes: Option<String>,
}

// The unrounded positive magnitude and point also identify a replayed adjustment.
fn positive_decimal(n: &Number) -> Option<Decimal> {
    if n.as_str().starts_with('-') {
        return None;
    }
    Decimal::magnitude(n).filter(|d| !d.digits.is_empty() && d.point <= 12)
}

pub(super) fn initial_amount(n: &Number) -> Result<Amount> {
    let raw = n.as_str();
    // The source only calls CreditWallet for positive inputs. A positive value
    // below half a ledger unit still reaches CreditWallet and is rejected there.
    if raw.starts_with('-')
        || !raw
            .split(['E', 'e'])
            .next()
            .unwrap_or("")
            .bytes()
            .any(|b| matches!(b, b'1'..=b'9'))
    {
        return Ok(Amount::default());
    }
    let units = positive_decimal(n)
        .and_then(|d| d.units(8))
        .and_then(Amount::from_units)
        .ok_or(Error::BatchWrite)?;
    (units > Amount::default())
        .then_some(units)
        .ok_or(Error::BatchWrite)
}

pub(super) async fn update(
    State(store): State<Store>,
    Path(id): Path<String>,
    h: HeaderMap,
    credential: AdminCredential,
    body: std::result::Result<Json<Request>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let (actor, restricted, scope) = match credential {
        AdminCredential::Unrestricted(claims) => {
            (Store::admin_on(&mut tx, &claims).await?.id, false, None)
        }
        AdminCredential::Key(key) => {
            let (owner, policy) = key.verified_policy(&mut tx).await?;
            let reader = ScopedPermission::BalanceWrite.authorize_policy(&policy)?;
            (owner, reader.restricted, Some(key.receipt_scope(&policy)?))
        }
    };
    if !crate::admin_compliance::accepted_on(&mut tx, &actor).await? {
        return Err(Error::Compliance);
    }
    let id = user_id(&id)?;
    let req = body.map_err(|_| Error::BadUpdate)?.0;
    let key = h
        .get("idempotency-key")
        .map(|k| k.to_str())
        .transpose()
        .map_err(|_| invalid_key())?
        .unwrap_or("")
        .trim();
    if key.len() > 128 || !key.bytes().all(|b| (33..=126).contains(&b)) {
        return Err(invalid_key());
    }
    if key.is_empty() && !store.8.idempotency.observe_only {
        return Err(Error::Protected(
            "IDEMPOTENCY_KEY_REQUIRED",
            "idempotency key is required",
        ));
    }
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let expires = (now / 1_000_000)
        .checked_add(store.8.idempotency.default_ttl_seconds)
        .filter(|t| t.checked_mul(1_000_000).is_some())
        .ok_or(Error::WalletReceiptUnavailable)?;
    let receipt_key = if key.is_empty() {
        None
    } else {
        let mut hash = Sha256::new();
        if let Some(scope) = &scope {
            hash.update(scope);
            hash.update([0]);
        }
        hash.update(key);
        Some(<[u8; 32]>::from(hash.finalize()))
    };
    let imported: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM installation WHERE singleton=1 AND native_dispatch=0)",
    )
    .fetch_one(&mut *tx)
    .await?;
    let receipt_time = ReceiptTime { now, expires };
    let prior = if imported && !key.is_empty() {
        policy::require_receipt_source(&mut tx).await?;
        let actor_scope = scope.unwrap_or_else(|| format!("admin:{actor}"));
        legacy::lookup(&store, &mut tx, &id, &actor_scope, key, &req, receipt_time).await?
    } else {
        legacy::Lookup::New
    };
    let (data, replay) = match prior {
        legacy::Lookup::Replay(old) => (old, true),
        lookup => {
            execute(
                &mut tx,
                &actor,
                &id,
                receipt_key,
                req,
                receipt_time,
                matches!(lookup, legacy::Lookup::Adopted),
            )
            .await?
        }
    };
    tx.commit().await?;
    let mut res = success(if restricted { json!({"id":id}) } else { data });
    if replay {
        res.headers_mut()
            .insert("x-idempotency-replayed", "true".parse().unwrap());
    }
    Ok(res)
}
fn invalid_key() -> Error {
    Error::Protected("IDEMPOTENCY_KEY_INVALID", "idempotency key is invalid")
}
fn one(result: sqlx::sqlite::SqliteQueryResult) -> Result<()> {
    (result.rows_affected() == 1)
        .then_some(())
        .ok_or(Error::BatchWrite)
}
#[derive(Clone, Copy)]
struct ReceiptTime {
    now: i64,     // microseconds
    expires: i64, // seconds, matching admin_wallet_receipts
}

async fn execute(
    db: &mut SqliteConnection,
    actor: &str,
    id: &str,
    receipt_key: Option<[u8; 32]>,
    req: Request,
    time: ReceiptTime,
    adopted: bool,
) -> Result<(Value, bool)> {
    let num = positive_decimal(&req.balance).ok_or(Error::BadUpdate)?;
    let amount =
        Amount::from_units(num.units(8).ok_or(Error::BadUpdate)?).ok_or(Error::BadUpdate)?;
    let op = req.operation.as_str();
    let kind = req.balance_type.as_deref().unwrap_or("");
    let days = req.bonus_validity_days.unwrap_or_default();
    let notes = req.notes.as_deref().unwrap_or("");
    if !matches!(op, "add" | "set" | "subtract")
        || !matches!(kind, "" | "recharge" | "bonus")
        || !(0..=3650).contains(&days)
    {
        return Err(Error::BadUpdate);
    }
    if amount == Amount::default() && op != "set" {
        return Err(Error::BatchWrite);
    }
    let now = time.now;
    let fp = Sha256::digest(
        json!([actor, id, num.digits, num.point, op, kind, days, notes])
            .to_string()
            .as_bytes(),
    );
    if let Some(digest) = receipt_key {
        sqlx::query("DELETE FROM admin_wallet_receipts WHERE expires_at<=?")
            .bind(now / 1_000_000)
            .execute(&mut *db)
            .await?;
        if let Some((prior, res)) = sqlx::query_as::<_, (Vec<u8>, String)>(
            "SELECT fingerprint,response FROM admin_wallet_receipts WHERE key_digest=?",
        )
        .bind(&digest[..])
        .fetch_optional(&mut *db)
        .await?
        {
            if prior != fp[..] {
                return Err(Error::WalletKeyConflict);
            }
            return Ok((serde_json::from_str(&res).map_err(|_| Error::Data)?, true));
        }
    }
    if adopted {
        return Err(Error::WalletReceiptUnavailable);
    }
    let visible: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL)")
            .bind(id)
            .fetch_one(&mut *db)
            .await?;
    if !visible {
        return Err(Error::NotFound);
    }
    policy::require_adjustment(db, id).await?;
    let source = format!("admin-wallet:{id}:{}", uuid::Uuid::now_v7());
    let cmd = ledger::Command {
        id,
        actor,
        source: &source,
        notes,
        now,
    };
    let is_recharge = op == "add" && kind != "bonus";
    let bonus = if is_recharge {
        policy::recharge_rewards(db, num.units(2).ok_or(Error::BadUpdate)?).await?
    } else {
        Amount::default()
    };
    let event_id = cmd.apply(db, op, kind, amount, bonus).await?;
    if is_recharge {
        // Only the principal participates. The wallet, referral and receipt commit together.
        use crate::affiliates::rebate::{self, Source};
        rebate::accrue(db, id, Source::AdminEvent(event_id), amount, now).await?;
    }
    let data = detail::read(db, id, true).await?;
    if let Some(digest) = receipt_key {
        one(sqlx::query("INSERT INTO admin_wallet_receipts(key_digest,fingerprint,response,expires_at) VALUES(?,?,?,?)").bind(&digest[..]).bind(&fp[..]).bind(data.to_string()).bind(time.expires).execute(db).await?)?;
    }
    Ok((data, false))
}
