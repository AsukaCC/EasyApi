use super::{Error, Record, Result, Store, cancel, provider_binding::imported_order, reconcile};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use std::time::{Duration, SystemTime};
use tokio::time::{MissedTickBehavior, interval, timeout};

#[cfg(test)]
mod tests;

fn due(doc: &Value, now: DateTime<Utc>) -> bool {
    doc["status"] == "PENDING"
        && (super::local_gateway_recharge(doc) || imported_order(doc))
        && doc["expires_at"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .is_some_and(|end| end <= now)
}

async fn expire(
    store: &Store,
    expected: &Value,
    now: DateTime<Utc>,
    checked: reconcile::Check,
) -> Result<bool> {
    if matches!(
        checked,
        reconcile::Check::Paid | reconcile::Check::PaidMismatch
    ) {
        return Ok(false);
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let id = expected["id"].as_str().ok_or(Error::Data)?;
    let row = sqlx::query_as::<_, Record>(
        "SELECT * FROM current_payment_orders WHERE id=? AND effective_status='PENDING'",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    let mut doc = row.open_internal(store)?;
    if doc != *expected || !due(&doc, now) {
        return Ok(false);
    }
    if imported_order(&doc) {
        super::available(&mut tx).await?;
        cancel::finish_imported(
            store,
            &mut tx,
            &doc,
            Some(checked),
            cancel::Disposition::Expired,
            now,
        )
        .await?;
    } else {
        doc["status"] = "EXPIRED".into();
        doc["updated_at"] = json!(now);
        store
            .save_fulfillment_record(&mut tx, &doc, "PENDING")
            .await?;
    }
    let audit = json!({"id":uuid::Uuid::now_v7(),"order_id":id,"action":"ORDER_EXPIRED","operator":"system",
        "detail":json!({"detail":"order expired"}).to_string(),"created_at":now});
    store
        .store_payment_record(&mut tx, "audit", &audit, now.timestamp_micros(), None)
        .await
        .map_err(|_| Error::OrderUnavailable)?;
    tx.commit().await?;
    Ok(true)
}

async fn sweep(store: &Store, zone: chrono_tz::Tz, cursor: &mut (i64, String)) -> Result<()> {
    let cutoff = DateTime::<Utc>::from(SystemTime::now());
    loop {
        let rows=sqlx::query_as::<_,Record>("SELECT * FROM current_payment_orders WHERE status='PENDING' AND effective_status='PENDING' AND order_type IN ('balance','subscription')
            AND (created_us,id)>(?,?) AND created_us<=? ORDER BY created_us,id LIMIT 64")
            .bind(cursor.0).bind(&cursor.1).bind(cutoff.timestamp_micros()).fetch_all(&store.0).await?;
        if rows.is_empty() {
            *cursor = (i64::MIN, String::new());
            return Ok(());
        }
        for row in rows {
            *cursor = (row.created_us, row.id.clone());
            let doc = row.open_internal(store)?;
            if !due(&doc, cutoff) {
                continue;
            }
            let result = async {
                let checked = reconcile::check_before_closing(store, &doc, zone)
                    .await?
                    .unwrap_or(reconcile::Check::Unconfirmed);
                expire(store, &doc, SystemTime::now().into(), checked).await
            }
            .await;
            if result.is_err() {
                store.log_warning("payment.expiry", "Payment order expiry deferred");
            }
        }
    }
}

fn pending_reconciliation(doc: &Value, now: DateTime<Utc>) -> bool {
    doc["status"] == "PENDING"
        && (super::local_gateway_recharge(doc)
            || super::provider_binding::imported_currency(doc).is_some())
        && doc["expires_at"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .is_some_and(|end| end > now)
        && ["payment_type", "provider_key"]
            .iter()
            .filter_map(|key| doc[*key].as_str())
            .any(|value| matches!(value.split('_').next(), Some("wxpay" | "alipay")))
}

async fn reconcile_pending(store: &Store, zone: chrono_tz::Tz) -> Result<()> {
    let now = DateTime::<Utc>::from(SystemTime::now());
    let mut cursor = (i64::MIN, String::new());
    let mut remaining = 20;
    loop {
        // Expiry and immutable provider binding live in the authenticated envelope.
        // Release the page's reader before making any provider requests.
        let rows = sqlx::query_as::<_, Record>(
            "SELECT * FROM current_payment_orders WHERE status='PENDING' AND effective_status='PENDING'
             AND (created_us,id)>(?,?) ORDER BY created_us,id LIMIT 64")
            .bind(cursor.0).bind(&cursor.1).fetch_all(&store.0).await?;
        if rows.is_empty() {
            return Ok(());
        }
        for row in rows {
            cursor = (row.created_us, row.id.clone());
            let doc = row.open_internal(store)?;
            if pending_reconciliation(&doc, now) {
                if reconcile::check_provider(store, &doc, false, Some(zone))
                    .await
                    .is_err()
                {
                    store.log_warning("payment.reconcile", "Pending payment verification deferred");
                }
                remaining -= 1;
                if remaining == 0 {
                    return Ok(());
                }
            }
        }
    }
}

pub async fn run_payment_reconciliation(store: &Store, zone: chrono_tz::Tz) {
    let mut ticks = interval(Duration::from_secs(60));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        if !matches!(
            timeout(Duration::from_secs(30), reconcile_pending(store, zone)).await,
            Ok(Ok(()))
        ) {
            store.log_warning("payment.reconcile", "Pending payment scan deferred");
        }
    }
}

pub async fn run_payment_expiry(store: &Store) {
    run_payment_expiry_in_zone(store, chrono_tz::Asia::Shanghai).await;
}

pub async fn run_payment_expiry_in_zone(store: &Store, zone: chrono_tz::Tz) {
    tokio::join!(run_expiry_scan(store, zone), run_refund_scan(store));
}

async fn run_refund_scan(store: &Store) {
    let mut ticks = interval(Duration::from_secs(60));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut imported_cursor = (i64::MIN, String::new());
    loop {
        ticks.tick().await;
        let (local, imported) = tokio::join!(
            super::ticket_refund::dispatch::sweep(store),
            timeout(
                Duration::from_secs(30),
                super::imported_refund::sweep(store, &mut imported_cursor)
            )
        );
        if local.is_err() || !matches!(imported, Ok(Ok(()))) {
            eprintln!("Refund scan deferred");
        }
    }
}

async fn run_expiry_scan(store: &Store, zone: chrono_tz::Tz) {
    let mut ticks = interval(Duration::from_secs(60));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut cursor = (i64::MIN, String::new());
    loop {
        ticks.tick().await;
        if !matches!(
            timeout(Duration::from_secs(30), sweep(store, zone, &mut cursor)).await,
            Ok(Ok(()))
        ) {
            eprintln!("Payment order expiry scan deferred");
        }
    }
}
