use super::{Error, Input, Result, Store, inquire, signature};
use crate::user_directory::{
    payment_orders::{Record, fulfillment},
    provider_directory::managed::easypay_query_config,
};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{Method, StatusCode},
};
use std::collections::BTreeMap;
use subtle::ConstantTimeEq;

type Reply = (StatusCode, &'static str);
const SUCCESS: Reply = (StatusCode::OK, "success");
const INVALID: Reply = (StatusCode::BAD_REQUEST, "verify failed");
const UNCONFIRMED: Reply = (StatusCode::BAD_GATEWAY, "confirm failed");

pub(in crate::user_directory) async fn receive(
    State(store): State<Store>,
    req: Request,
    zone: chrono_tz::Tz,
) -> Reply {
    let (parts, body) = req.into_parts();
    let body = if parts.method == Method::GET {
        parts.uri.query().unwrap_or_default().as_bytes().to_vec()
    } else {
        match to_bytes(body, 1 << 20).await {
            Ok(bytes) => bytes.to_vec(),
            Err(_) => return (StatusCode::BAD_REQUEST, "failed to read body"),
        }
    };
    handle(&store, &body, zone)
        .await
        .unwrap_or((StatusCode::INTERNAL_SERVER_ERROR, "handle failed"))
}

fn parse(body: &[u8]) -> Option<BTreeMap<String, String>> {
    if body.contains(&b';')
        || body.iter().enumerate().any(|(i, &b)| {
            b == b'%'
                && !body
                    .get(i + 1..i + 3)
                    .is_some_and(|s| s.iter().all(u8::is_ascii_hexdigit))
        })
    {
        return None;
    }
    let mut fields = BTreeMap::new();
    for (k, v) in form_urlencoded::parse(body) {
        if !matches!(
            k.as_ref(),
            "pid"
                | "trade_no"
                | "out_trade_no"
                | "type"
                | "name"
                | "money"
                | "trade_status"
                | "param"
                | "sign"
                | "sign_type"
        ) || (k != "name" && v.contains(['&', '=']))
            || fields.insert(k.into_owned(), v.into_owned()).is_some()
        {
            return None;
        }
    }
    Some(fields)
}

async fn candidate(
    store: &Store,
    external: &str,
) -> Result<Option<(String, Input, Option<String>)>> {
    let mut tx = store.0.begin().await?;
    let orders = sqlx::query_as::<_, Record>(
        "SELECT * FROM reconcilable_payment_orders WHERE trade_no=? LIMIT 2",
    )
    .bind(external)
    .fetch_all(&mut *tx)
    .await?;
    let (instance, order) = match orders.as_slice() {
        [row] => {
            let doc = row.open_internal(store)?;
            let Some(binding) = super::Binding::resolve(store, &mut tx, &doc).await? else {
                return Ok(None);
            };
            (binding.instance, Some(row.id.clone()))
        }
        [] => {
            let ids = sqlx::query_scalar::<_,String>("SELECT id FROM active_payment_channels WHERE channel->>'provider'='easypay' LIMIT 2").fetch_all(&mut *tx).await?;
            let [id] = ids.as_slice() else {
                return Ok(None);
            };
            (id.clone(), None)
        }
        _ => return Err(Error::OrderUnavailable),
    };
    let config = match easypay_query_config(store, &mut tx, &instance).await {
        Err(Error::PaymentConfigUnproven) => None,
        result => result?,
    };
    tx.commit().await?;
    Ok(config.map(|c| (instance, c, order)))
}

async fn handle(store: &Store, body: &[u8], zone: chrono_tz::Tz) -> Result<Reply> {
    let fields = parse(body);
    let field = |k: &str| {
        fields
            .as_ref()
            .and_then(|f| f.get(k))
            .map_or("", String::as_str)
    };
    let external = field("out_trade_no");
    let Some((instance, config, order)) = candidate(store, external).await? else {
        return Ok(SUCCESS);
    };
    let Some(fields) = fields.as_ref() else {
        return Ok(INVALID);
    };
    let expected = signature(
        fields.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        config.field("pkey"),
    );
    if !bool::from(expected.as_bytes().ct_eq(field("sign").as_bytes()))
        || field("pid").trim() != config.field("pid").trim()
    {
        return Ok(INVALID);
    }
    let Some(amount) = crate::groups::point_units(field("money"), 8)
        .ok()
        .filter(|v| *v > 0)
    else {
        return Ok(INVALID);
    };
    if field("trade_status") != "TRADE_SUCCESS" {
        return Ok(SUCCESS);
    }
    let Ok(Some(result)) = inquire(&config, external).await else {
        return Ok(UNCONFIRMED);
    };
    let trade = field("trade_no");
    if !result.paid
        || result.amount.is_none_or(|v| v.abs_diff(amount) > 500_000)
        || (!result.trade.is_empty() && !trade.is_empty() && result.trade != trade)
    {
        return Ok(UNCONFIRMED);
    }
    if let Some(id) = order {
        let trade = if result.trade.is_empty() {
            trade
        } else {
            &result.trade
        };
        settle(
            store,
            &id,
            VerifiedPayment {
                external,
                instance: &instance,
                pid: config.field("pid").trim(),
                amount,
                trade,
            },
            zone,
        )
        .await?;
    }
    Ok(SUCCESS)
}

struct VerifiedPayment<'a> {
    external: &'a str,
    instance: &'a str,
    pid: &'a str,
    amount: i128,
    trade: &'a str,
}

async fn settle(
    store: &Store,
    id: &str,
    payment: VerifiedPayment<'_>,
    zone: chrono_tz::Tz,
) -> Result<()> {
    let VerifiedPayment {
        external,
        instance,
        pid,
        amount,
        trade,
    } = payment;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let Some(order) = sqlx::query_as::<_, Record>(
        "SELECT * FROM reconcilable_payment_orders WHERE id=? AND trade_no=?",
    )
    .bind(id)
    .bind(external)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(());
    };
    let doc = order.open_internal(store)?;
    let binding = super::Binding::resolve(store, &mut tx, &doc)
        .await?
        .ok_or(Error::OrderUnavailable)?;
    let expected = crate::groups::point_units(
        doc["pay_amount"].as_number().ok_or(Error::Data)?.as_str(),
        8,
    )
    .map_err(|_| Error::Data)?;
    if !super::accepts_cny_payment(&doc)
        || binding.instance != instance
        || !binding.matches_merchant(pid)
        || amount.abs_diff(expected) > 1_000_000
        || (!trade.is_empty() && !super::super::provider_binding::matches_trade(&doc, trade))
    {
        return Err(Error::OrderUnavailable);
    }
    match doc["status"].as_str() {
        Some("PENDING" | "CANCELLED" | "EXPIRED") => {
            if !store
                .mark_provider_paid(
                    &mut tx,
                    &doc,
                    crate::groups::point_number(amount, 8),
                    trade,
                    "easypay",
                )
                .await?
            {
                tx.commit().await?;
                return Ok(());
            }
        }
        Some("PAID" | "FAILED" | "RECHARGING")
            if (super::super::provider_binding::imported_order(&doc)
                || doc["__archive_v1"]["easypay_payment_confirmed"] == true)
                && doc["paid_at"].is_string() => {}
        Some(
            "COMPLETED" | "REFUND_PENDING" | "REFUND_REQUESTED" | "REFUNDING"
            | "PARTIALLY_REFUNDED" | "REFUNDED" | "REFUND_FAILED",
        ) => return Ok(()),
        _ => return Err(Error::OrderUnavailable),
    }
    tx.commit().await?;
    if !fulfillment::confirmed_payment(store, id, Some(zone)).await? {
        return Err(Error::OrderUnavailable);
    }
    Ok(())
}
