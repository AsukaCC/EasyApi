use super::{Pkcs1v15Sign, RsaPublicKey, STANDARD, Sha256, public_key};
use crate::user_directory::payment_orders::provider_binding::{
    accepts_cny_payment, merchant_matches, resolve,
};
use crate::user_directory::{
    payment_orders::{Error, Record, Result, Store, fulfillment},
    provider_directory::managed::alipay_query_config,
};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::StatusCode,
};
use base64::Engine;
use sha2::Digest;
use std::collections::BTreeMap;

type Reply = (StatusCode, &'static str);
const SUCCESS: Reply = (StatusCode::OK, "success");
const INVALID: Reply = (StatusCode::BAD_REQUEST, "verify failed");

pub(in crate::user_directory) async fn receive(
    State(store): State<Store>,
    req: Request,
    zone: chrono_tz::Tz,
) -> Reply {
    let Ok(body) = to_bytes(req.into_body(), 1 << 20).await else {
        return (StatusCode::BAD_REQUEST, "failed to read body");
    };
    handle(&store, &body, zone)
        .await
        .unwrap_or((StatusCode::INTERNAL_SERVER_ERROR, "handle failed"))
}

fn verified(fields: &BTreeMap<String, String>, public: &RsaPublicKey) -> bool {
    let Some(sig) = fields.get("sign").and_then(|s| STANDARD.decode(s).ok()) else {
        return false;
    };
    let mut pairs: Vec<_> = fields
        .iter()
        .filter(|(k, v)| {
            !matches!(k.as_str(), "sign" | "sign_type" | "alipay_cert_sn") && !v.trim().is_empty()
        })
        .map(|(k, v)| format!("{k}={}", v.trim()))
        .collect();
    pairs.sort_unstable();
    public
        .verify(
            Pkcs1v15Sign::new::<Sha256>(),
            &Sha256::digest(pairs.join("&")),
            &sig,
        )
        .is_ok()
}

async fn handle(store: &Store, body: &[u8], zone: chrono_tz::Tz) -> Result<Reply> {
    let mut fields = BTreeMap::new();
    for (k, v) in form_urlencoded::parse(body) {
        if fields.insert(k.into_owned(), v.into_owned()).is_some() {
            return Ok(INVALID);
        }
    }
    let field = |key: &str| fields.get(key).map_or("", String::as_str);
    let external = field("out_trade_no");
    let mut tx = store.0.begin().await?;
    let rows = sqlx::query_as::<_, Record>(
        "SELECT * FROM reconcilable_payment_orders WHERE trade_no=? LIMIT 2",
    )
    .bind(external)
    .fetch_all(&mut *tx)
    .await?;
    let (instance, id) = match rows.as_slice() {
        [row] => {
            let doc = row.open_internal(store)?;
            let Some((provider, instance)) = resolve(store, &mut tx, &doc).await? else {
                if doc["provider_key"] == "alipay"
                    || super::super::provider_binding::imported_order(&doc)
                {
                    return Err(Error::OrderUnavailable);
                }
                return Ok(SUCCESS);
            };
            if provider != "alipay" {
                return Ok(SUCCESS);
            }
            (instance, Some(row.id.clone()))
        }
        [] => {
            let ids=sqlx::query_scalar::<_,String>("SELECT id FROM active_payment_channels WHERE channel->>'provider'='alipay' LIMIT 2").fetch_all(&mut *tx).await?;
            let [id] = ids.as_slice() else {
                return Ok(SUCCESS);
            };
            (id.clone(), None)
        }
        _ => return Err(Error::OrderUnavailable),
    };
    let Some(config) = alipay_query_config(store, &mut tx, &instance).await? else {
        return if id.is_some() {
            Err(Error::OrderUnavailable)
        } else {
            Ok(SUCCESS)
        };
    };
    tx.commit().await?;
    let Ok(public) = public_key(&config) else {
        return Ok(INVALID);
    };
    if !verified(&fields, &public) {
        return Ok(INVALID);
    }
    let Some(amount) = ["total_amount", "receipt_amount", "buyer_pay_amount"]
        .into_iter()
        .find_map(|k| crate::groups::point_units(field(k).trim(), 8).ok())
    else {
        return Ok(INVALID);
    };
    let Some(id) = id else { return Ok(SUCCESS) };
    if !matches!(field("trade_status"), "TRADE_SUCCESS" | "TRADE_FINISHED") {
        return Ok(SUCCESS);
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let Some(row) = sqlx::query_as::<_, Record>(
        "SELECT * FROM reconcilable_payment_orders WHERE id=? AND trade_no=?",
    )
    .bind(&id)
    .bind(external)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(SUCCESS);
    };
    let doc = row.open_internal(store)?;
    let trade = field("trade_no").trim();
    let app = field("app_id").trim();
    let expected = crate::groups::point_units(
        doc["pay_amount"].as_number().ok_or(Error::Data)?.as_str(),
        8,
    )
    .map_err(|_| Error::Data)?;
    if !accepts_cny_payment(&doc)
        || !resolve(store, &mut tx, &doc)
            .await?
            .is_some_and(|(p, id)| p == "alipay" && id == instance)
        || app.is_empty()
        || app != config.field("appId").trim()
        || !merchant_matches(&doc, "merchant_app_id", app)
        || amount <= 0
        || amount.abs_diff(expected) > 1_000_000
        || trade.is_empty()
        || doc["payment_trade_no"]
            .as_str()
            .is_some_and(|v| !v.is_empty() && v != external && v != trade)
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
                    "alipay",
                )
                .await?
            {
                tx.commit().await?;
                return Ok(SUCCESS);
            }
        }
        Some("PAID" | "FAILED" | "RECHARGING")
            if (super::super::provider_binding::imported_order(&doc)
                || doc["__archive_v1"]["alipay_payment_confirmed"] == true)
                && doc["paid_at"].is_string() => {}
        Some(
            "COMPLETED" | "REFUNDED" | "REFUND_PENDING" | "REFUNDING" | "PARTIALLY_REFUNDED"
            | "REFUND_REQUESTED" | "REFUND_FAILED",
        ) => return Ok(SUCCESS),
        _ => return Err(Error::OrderUnavailable),
    }
    tx.commit().await?;
    if !fulfillment::confirmed_payment(store, &id, Some(zone)).await? {
        return Err(Error::OrderUnavailable);
    }
    Ok(SUCCESS)
}
