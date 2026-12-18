//! Reconcile a still-live upstream adjustment receipt before permitting a new wallet effect.
use super::{Error, Request, Result, Store};
use crate::{accounts::go_json, auth::scoped::legacy_receipt_namespace};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

impl Store {
    pub const LEGACY_BALANCE_SCOPE: &'static str = "admin.users.balance.update";
}

fn aad(scope: &str, hash: &str, fp: &str) -> String {
    format!("admin-wallet/replay/{scope}/{hash}/{fp}")
}

fn fingerprint(user_id: &str, actor: &str, req: &Request) -> Result<String> {
    #[derive(Serialize)]
    struct Payload<'a> {
        user_id: &'a str,
        body: Body<'a>,
    }
    #[derive(Serialize)]
    struct Body<'a> {
        balance: Value,
        operation: &'a str,
        balance_type: &'a str,
        bonus_validity_days: i64,
        notes: &'a str,
    }
    let mut balance = Value::Number(req.balance.clone());
    go_json::normalize_numbers(&mut balance).ok_or(Error::BadUpdate)?;
    let payload = Payload {
        user_id,
        body: Body {
            balance,
            operation: &req.operation,
            balance_type: req.balance_type.as_deref().unwrap_or_default(),
            bonus_validity_days: req.bonus_validity_days.unwrap_or_default(),
            notes: req.notes.as_deref().unwrap_or_default(),
        },
    };
    let json = go_json::encode(&payload).ok_or(Error::BadUpdate)?;
    Ok(hex::encode(Sha256::digest(format!(
        "POST\n/api/v1/admin/users/:id/balance\n{actor}\n{json}"
    ))))
}

#[derive(sqlx::FromRow)]
struct Record {
    fingerprint: String,
    status: String,
    locked_us: Option<i64>,
    envelope: Option<Vec<u8>>,
}

pub(super) enum Lookup {
    New,
    Replay(Value),
    Adopted,
}

pub(super) async fn lookup(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    actor: &str,
    key: &str,
    req: &Request,
    time: super::ReceiptTime,
) -> Result<Lookup> {
    let now = time.now;
    let scope = if actor.starts_with("admin-key:") {
        legacy_receipt_namespace(Store::LEGACY_BALANCE_SCOPE, actor)
    } else {
        Store::LEGACY_BALANCE_SCOPE.to_owned()
    };
    let hash = hex::encode(Sha256::digest(key));
    let record: Option<Record> = sqlx::query_as(
        "SELECT fingerprint,status,locked_us,envelope FROM legacy_admin_balance_receipts WHERE scope=? AND key_hash=? AND expires_us>?")
        .bind(&scope).bind(&hash).bind(now).fetch_optional(&mut *db).await?;
    let Some(row) = record else {
        if actor.starts_with("admin-key:") {
            // A previously used key policy may have been restored after the snapshot.
            let reserved: Option<String> = sqlx::query_scalar("SELECT fingerprint FROM legacy_scoped_admin_receipts WHERE scope=? AND key_hash=? AND expires_us>?")
                .bind(&scope).bind(&hash).bind(now).fetch_optional(db).await?;
            if let Some(prior) = reserved {
                return Err(if prior == fingerprint(id, actor, req)? {
                    Error::WalletReceiptUnavailable
                } else {
                    Error::WalletKeyConflict
                });
            }
        }
        return Ok(Lookup::New);
    };
    let fp = fingerprint(id, actor, req)?;
    if fp != row.fingerprint {
        return Err(Error::WalletKeyConflict);
    }
    let retry = row
        .locked_us
        .map(|t| (t.saturating_sub(now) / 1_000_000).max(1));
    match row.status.as_str() {
        "succeeded" => {
            let blob = row.envelope.ok_or(Error::WalletReceiptUnavailable)?;
            let raw = store
                .archive_open(&aad(&scope, &hash, &fp), &blob)
                .map_err(|_| Error::WalletReceiptUnavailable)?;
            let value: Value =
                serde_json::from_slice(&raw).map_err(|_| Error::WalletReceiptUnavailable)?;
            if !value.as_object().is_some_and(|o| o.is_empty()) && value["id"].as_str() != Some(id)
            {
                return Err(Error::WalletReceiptUnavailable);
            }
            Ok(Lookup::Replay(value))
        }
        "processing" => Err(Error::WalletReceipt(
            crate::proxies::Error::ImportInProgress(retry),
        )),
        "failed_retryable" if row.locked_us.is_some_and(|t| t > now) => Err(Error::WalletReceipt(
            crate::proxies::Error::Backoff(retry.unwrap_or(1)),
        )),
        "failed_retryable" => {
            // This update and the native receipt commit in the same adjustment transaction.
            sqlx::query("UPDATE legacy_admin_balance_receipts SET status='adopted',locked_us=NULL,expires_us=? WHERE scope=? AND key_hash=?")
                .bind(time.expires * 1_000_000).bind(scope).bind(hash).execute(db).await?;
            Ok(Lookup::New)
        }
        "adopted" => Ok(Lookup::Adopted),
        _ => Err(Error::WalletReceiptUnavailable),
    }
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub fn balance_confirmation(raw: &str) -> Option<String> {
        if raw.trim().is_empty() {
            return Some("{}".into());
        }
        let data: Value = serde_json::from_str(raw).ok()?;
        let obj = data.as_object()?;
        if obj.is_empty() {
            return Some("{}".into());
        }
        uuid::Uuid::parse_str(data["id"].as_str()?).ok()?;
        // GetByID for an adjustment returns a shallow AdminUser. Preserve the redacted
        // snapshot. Unexpected nested objects, API keys and truncated results cannot replay.
        let valid = obj.iter().all(|(k, v)| match k.as_str() {
            "id"
            | "email"
            | "username"
            | "role"
            | "status"
            | "notes"
            | "balance_notify_threshold_type" => v.is_string(),
            "available_balance"
            | "recharge_balance"
            | "bonus_balance"
            | "overdraft_amount"
            | "frozen_recharge_balance"
            | "frozen_bonus_balance"
            | "total_balance"
            | "next_expiring_bonus_amount"
            | "concurrency"
            | "total_recharged"
            | "rpm_limit" => v.is_number(),
            "balance_notify_threshold" => v.is_null() || v.is_number(),
            "last_used_at"
            | "last_active_at"
            | "deleted_at"
            | "created_at"
            | "updated_at"
            | "next_bonus_expires_at" => {
                v.is_null()
                    || v.as_str()
                        .is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok())
            }
            "balance_notify_enabled" => v.is_boolean(),
            "allowed_groups" => {
                v.is_null()
                    || v.as_array().is_some_and(|a| {
                        a.iter()
                            .all(|g| g.as_str().is_some_and(|s| uuid::Uuid::parse_str(s).is_ok()))
                    })
            }
            "group_rates" => v.as_object().is_some_and(|o| {
                o.iter()
                    .all(|(id, rate)| uuid::Uuid::parse_str(id).is_ok() && rate.is_number())
            }),
            "balance_notify_extra_emails" => {
                v.is_null()
                    || v.as_array().is_some_and(|a| {
                        a.iter().all(|e| {
                            e.as_object().is_some_and(|o| {
                                o.iter().all(|(k, v)| match k.as_str() {
                                    "email" => v.is_string(),
                                    "disabled" | "verified" => v.is_boolean(),
                                    _ => false,
                                })
                            })
                        })
                    })
            }
            _ => false,
        });
        valid.then(|| data.to_string())
    }

    pub fn seal_balance_confirmation(
        &self,
        scope: &str,
        key: &str,
        fp: &str,
        raw: &str,
    ) -> anyhow::Result<Vec<u8>> {
        let aad = aad(scope, key, fp);
        let sealed = self
            .archive_seal(&aad, raw.as_bytes())
            .map_err(|_| anyhow::anyhow!("cannot encrypt wallet receipt"))?;
        let read = self
            .archive_open(&aad, &sealed)
            .map_err(|_| anyhow::anyhow!("cannot verify wallet receipt"))?;
        anyhow::ensure!(
            read.as_slice() == raw.as_bytes(),
            "wallet receipt content mismatch"
        );
        Ok(sealed)
    }
}
