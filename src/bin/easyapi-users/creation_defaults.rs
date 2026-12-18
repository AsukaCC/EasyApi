//! Keep effective defaults separate from historical users' opening balances.
use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use easyapi::wallet::Amount;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::{fs::File, io::Read, path::Path};

#[derive(Serialize)]
pub(super) struct Audit {
    balance_origin: &'static str,
    subscriptions: Option<usize>,
    creation_enabled: bool,
}
pub(super) struct Snapshot {
    blacklist: Vec<(String, String)>,
    origin: &'static str,
    balance: Option<String>,
    subscriptions: Option<Vec<Subscription>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Deployment {
    source_id: String,
    user_balance: String,
}

fn deployment(path: &Path, source: &str) -> Result<String> {
    let file = File::open(path).context("cannot open legacy creation configuration evidence")?;
    ensure!(
        file.metadata()?.is_file(),
        "expected regular configuration evidence file"
    );
    let mut buf = Vec::new();
    file.take(4097).read_to_end(&mut buf)?;
    ensure!(buf.len() <= 4096, "configuration evidence exceeds bound");
    let config: Deployment = serde_json::from_slice(&buf)
        .ok()
        .context("invalid legacy creation configuration evidence")?;
    ensure!(
        source == config.source_id,
        "legacy creation configuration source mismatch"
    );
    match classify(&config.user_balance) {
        Balance::Known(v) => Ok(v),
        _ => anyhow::bail!("unrepresentable deployment default balance"),
    }
}

enum Balance {
    Known(String),
    Fallback,
    Unsupported,
}

// Compare the decimal input with the old float parser's value at the ledger scale.
// A different amount, including an underflow to zero, must never become a certified default.
fn decimal_key(raw: &str) -> Option<(String, i64)> {
    let raw = raw.strip_prefix('+').unwrap_or(raw);
    let (base, exp) = match raw.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i64>().ok()?),
        None => (raw, 0),
    };
    let (whole, frac) = base.split_once('.').unwrap_or((base, ""));
    let digits = format!("{whole}{frac}");
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let sig = digits.trim_start_matches('0');
    if sig.is_empty() {
        return Some((String::new(), 0));
    }
    let key = sig.trim_end_matches('0');
    Some((
        key.to_owned(),
        exp.checked_sub(frac.len() as i64)?
            .checked_add((sig.len() - key.len()) as i64)?,
    ))
}

fn classify(raw: &str) -> Balance {
    if raw.contains('_') || raw.to_ascii_lowercase().contains("0x") {
        return Balance::Unsupported;
    }
    let Ok(v) = raw.parse::<f64>() else {
        return Balance::Fallback;
    };
    if v.is_nan() || v < 0.0 {
        return Balance::Fallback;
    }
    if !v.is_finite() {
        return Balance::Unsupported;
    }
    let canonical = format!("{:.8}", v.abs());
    let unsigned = raw.strip_prefix('-').unwrap_or(raw);
    let source_key = decimal_key(unsigned);
    // Go's wallet converts the shortest round-trip float representation back to decimal.
    // A large float's fixed eight-place spelling can look exact but grant a different amount.
    if Amount::parse(&canonical).is_some()
        && source_key.is_some()
        && source_key == decimal_key(&canonical)
        && source_key == decimal_key(&v.abs().to_string())
    {
        Balance::Known(canonical)
    } else {
        Balance::Unsupported
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    group_id: Option<String>,
    validity_days: Option<i64>,
}
#[derive(Serialize)]
struct Subscription {
    group_id: String,
    validity_days: i64,
}

fn subscriptions(raw: &str) -> Option<Vec<Subscription>> {
    if raw.trim().is_empty() {
        return Some(vec![]);
    }
    let items: Option<Vec<Option<Input>>> = serde_json::from_str(raw).ok()?;
    let mut result = Vec::new();
    for item in items.into_iter().flatten().flatten() {
        let id = item.group_id.unwrap_or_default();
        let days = item.validity_days.unwrap_or_default();
        if id.is_empty() || days <= 0 {
            continue;
        }
        uuid::Uuid::parse_str(&id).ok()?;
        result.push(Subscription {
            group_id: id,
            validity_days: days.min(36500),
        });
    }
    Some(result)
}

impl Stage {
    pub(super) async fn collect_creation_defaults(&mut self, pg: &mut PgConnection) -> Result<()> {
        let blacklist: Option<String> = sqlx::query_scalar(
            "SELECT value FROM public.settings WHERE key='registration_email_blacklist'",
        )
        .fetch_optional(&mut *pg)
        .await?;
        // The settings schema is verified by collect_grants in this same transaction.
        let rows:Vec<(String,Option<String>)>=sqlx::query_as("SELECT key, CASE WHEN octet_length(value)<=$1 THEN value END FROM public.settings WHERE key IN ('default_balance','default_subscriptions')").bind(MAX_ROW as i32).fetch_all(pg).await?;
        let mut bal = Balance::Fallback;
        let mut subs = Some(vec![]);
        for (key, value) in rows {
            if key == "default_balance" {
                bal = value
                    .as_deref()
                    .map(classify)
                    .unwrap_or(Balance::Unsupported);
            } else {
                subs = value.as_deref().and_then(subscriptions);
            }
        }
        let (origin, balance) = match bal {
            Balance::Known(v) => ("pg", Some(v)),
            Balance::Unsupported => ("unsupported", None),
            Balance::Fallback => match std::env::var_os("EASYAPI_LEGACY_CREATION_DEFAULTS_FILE") {
                Some(p) => ("deployment", Some(deployment(Path::new(&p), &self.source)?)),
                None => ("missing_deployment", None),
            },
        };
        self.creation_defaults = Some(Snapshot {
            blacklist: blacklist
                .as_deref()
                .map(easyapi::legacy_blacklist_entries)
                .unwrap_or_default(),
            origin,
            balance,
            subscriptions: subs,
        });
        Ok(())
    }

    pub(super) async fn install_creation_defaults(&mut self, path: &Path) -> Result<Audit> {
        let s = self
            .creation_defaults
            .take()
            .context("missing creation defaults snapshot")?;
        let count = s.subscriptions.as_ref().map(Vec::len);
        let subs = s
            .subscriptions
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        sqlx::query("INSERT INTO registration_email_blacklist(position,email,inbox) SELECT key,json_extract(value,'$[0]'),json_extract(value,'$[1]') FROM json_each(?)").bind(serde_json::to_string(&s.blacklist)?).execute(&mut *tx).await?;
        let readback: Vec<(String, String)> = sqlx::query_as(
            "SELECT email,inbox FROM registration_email_blacklist ORDER BY position",
        )
        .fetch_all(&mut *tx)
        .await?;
        ensure!(
            readback == s.blacklist,
            "registration blacklist readback mismatch"
        );
        sqlx::query("INSERT INTO legacy_user_creation_defaults(singleton,source_id,balance_origin,default_balance,subscriptions) VALUES(1,?,?,?,?)").bind(&self.source).bind(s.origin).bind(&s.balance).bind(&subs).execute(&mut *tx).await?;
        let row:(String,Option<String>,Option<String>)=sqlx::query_as("SELECT c.balance_origin,c.default_balance,c.subscriptions FROM legacy_user_creation_defaults c JOIN legacy_usage_manifest USING(singleton,source_id) JOIN legacy_email_identity_manifest USING(singleton,source_id) WHERE c.source_id=?").bind(&self.source).fetch_one(&mut *tx).await.context("creation defaults provenance mismatch")?;
        ensure!(
            row.0 == s.origin && row.1 == s.balance && row.2 == subs,
            "creation defaults readback mismatch"
        );
        let effective: Option<(String, String)> = sqlx::query_as(
            "SELECT default_balance,subscriptions FROM effective_user_creation_policy",
        )
        .fetch_optional(&mut *tx)
        .await?;
        ensure!(
            effective == s.balance.zip(subs),
            "effective creation policy mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(Audit {
            balance_origin: s.origin,
            subscriptions: count,
            creation_enabled: effective.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pg_invalid_uses_fallback_but_inexact_never_becomes_zero_or_fallback() {
        for raw in ["", " -1", "invalid", "-12", "NaN"] {
            assert!(matches!(classify(raw), Balance::Fallback));
        }
        for raw in [
            "1e-20",
            "0x1p4",
            "1.234567891",
            "999999999999.99999999",
            "999999999999.12341309",
            "+Inf",
        ] {
            assert!(matches!(classify(raw), Balance::Unsupported));
        }
        for (raw, want) in [
            ("+.1200", "0.12000000"),
            ("-0", "0.00000000"),
            ("001e-8", "0.00000001"),
        ] {
            assert!(matches!(classify(raw),Balance::Known(v) if v==want));
        }
    }
    #[test]
    fn subscription_order_duplicates_and_unknown_inputs_remain_distinct() {
        let id = "00000000-0000-4000-8000-000000000004";
        let items=subscriptions(&format!(r#"[null,{{}},{{"group_id":"{id}","validity_days":2}},{{"group_id":"{id}","validity_days":80000}},{{"validity_days":0}}]"#)).unwrap();
        assert_eq!(
            items.iter().map(|v| v.validity_days).collect::<Vec<_>>(),
            [2, 36500]
        );
        for raw in [
            "{}",
            "broken",
            r#"[{"Group_ID":"nonstandard","validity_days":4}]"#,
        ] {
            assert!(subscriptions(raw).is_none());
        }
    }
}
