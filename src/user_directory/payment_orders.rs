mod airwallex;
pub(super) use airwallex::receive as receive_airwallex;
mod alipay;
pub(super) mod wechat_oauth;
mod wxpay;
pub(super) use alipay::receive as receive_alipay;
pub(super) use wxpay::receive as receive_wxpay;
mod archive;
pub(super) mod cancel;
mod cancel_limit;
pub(super) mod create;
pub(super) mod dashboard;
mod dispatch;
mod easypay;
pub(super) use easypay::receive as receive_easypay;
mod expiry;
pub use expiry::{run_payment_expiry, run_payment_expiry_in_zone, run_payment_reconciliation};
mod fulfillment;
pub(super) use fulfillment::admin_retry;
pub(super) mod imported_refund;
pub(super) mod member;
mod notice;
mod opening;
mod pricing;
mod provider_binding;
pub(super) mod public_verify;
mod purchase;
mod recharge_limit;
mod reconcile;
mod record;
pub(super) mod refund_detail;
pub(super) mod refund_quote;
mod refund_recovery;
pub(super) mod resume;
mod return_url;
pub(super) mod settled_refund;
mod stripe;
pub(super) mod ticket_refund;
pub(super) mod webhook;
use super::{AdminCredential, Error, Result, ScopedPermission, success};
use crate::{
    Store,
    usage_history::{ListParams, list_pagination},
};
pub(super) use archive::archive;
use axum::{
    extract::{Path, RawQuery, State},
    http::HeaderMap,
    response::Response,
};
pub(crate) use record::RebateOrder;
use record::Record;
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

fn local_gateway_recharge(doc: &Value) -> bool {
    if doc["order_type"] != "balance" || doc["__archive_v1"].get("source").is_some() {
        return false;
    }
    let archive = &doc["__archive_v1"];
    match doc["provider_key"].as_str() {
        Some("airwallex") => {
            let snapshot = &archive["provider_snapshot"];
            snapshot["provider_key"] == "airwallex"
                && snapshot["currency"] == "CNY"
                && snapshot["provider_instance_id"].is_string()
                && snapshot["provider_instance_id"] == doc["provider_instance_id"]
        }
        Some("stripe") => archive["stripe_intent_form"].is_string(),
        Some(provider @ ("easypay" | "alipay" | "wxpay")) => {
            let snapshot = &archive["provider_snapshot"];
            let merchant_field = if provider == "alipay" {
                "merchant_app_id"
            } else {
                "merchant_id"
            };
            snapshot["provider_key"] == provider
                && snapshot["provider_instance_id"].is_string()
                && snapshot["provider_instance_id"] == doc["provider_instance_id"]
                && (provider != "wxpay"
                    || (snapshot["currency"] == "CNY"
                        && snapshot["merchant_app_id"]
                            .as_str()
                            .is_some_and(|v| !v.trim().is_empty())))
                && snapshot[merchant_field]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
                && doc["wallet_only"] == false
        }
        _ => false,
    }
}

pub(super) async fn query_refund(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, ScopedPermission::PaymentRefund)
        .await?;
    let order = order_id(&raw)?;
    available(&mut tx).await?;
    let record:Option<(String,bool)>=sqlx::query_as("SELECT id,local FROM (
        SELECT id,created_at_us,1 local FROM ticket_payment_refunds WHERE order_id=?1 AND status IN ('SUBMITTING','PENDING')
        UNION ALL SELECT id,created_at_us,0 local FROM legacy_payment_refunds WHERE order_id=?1 AND status IN ('SUBMITTING','PENDING')
        ) ORDER BY created_at_us DESC,id DESC LIMIT 1").bind(&order).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    match record {
        Some((id, true)) => Ok(success(ticket_refund::dispatch::query(&store, &id).await?)),
        Some((id, false)) => Ok(success(imported_refund::query(&store, &id, &order).await?)),
        None => Err(Error::OrderCreate(
            axum::http::StatusCode::NOT_FOUND,
            "PENDING_REFUND_NOT_FOUND",
            "pending refund not found",
        )),
    }
}

pub(super) async fn list(
    State(store): State<Store>,
    actor: super::AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    actor
        .actor_on(&mut tx, super::ScopedPermission::PaymentRead)
        .await?;
    available(&mut tx).await?;
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let data = list_on(&store, &mut tx, &p, None).await?;
    tx.commit().await?;
    Ok(success(data))
}

pub(super) async fn available(db: &mut SqliteConnection) -> Result<()> {
    let ok:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation i LEFT JOIN legacy_hold_manifest h USING(singleton) LEFT JOIN legacy_payment_order_manifest o USING(singleton) LEFT JOIN legacy_usage_manifest u USING(singleton) WHERE (i.native_dispatch=1 AND u.singleton IS NULL AND h.singleton IS NULL AND o.singleton IS NULL) OR (i.native_dispatch=0 AND u.source_id=h.source_id AND h.source_id=o.source_id))").fetch_one(db).await?;
    ok.then_some(()).ok_or(Error::OrderUnavailable)
}

pub(super) async fn pending_for_provider(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<i64> {
    use futures_util::TryStreamExt;
    available(db).await?;
    let mut rows=sqlx::query_as::<_,Record>("SELECT * FROM current_payment_orders WHERE effective_status IN ('PENDING','PAID','RECHARGING')").fetch(db);
    let mut count = 0;
    while let Some(row) = rows.try_next().await? {
        if row.open_internal(store)?["provider_instance_id"] == id {
            count += 1;
        }
    }
    Ok(count)
}

fn filtered<'a>(
    select: &str,
    p: &'a ListParams<'_>,
    owner: Option<&'a str>,
) -> QueryBuilder<'a, Sqlite> {
    let mut q = QueryBuilder::new(select.to_owned());
    q.push(" FROM current_payment_orders WHERE 1=1");
    if let Some(id) = owner {
        q.push(" AND parent=").push_bind(id);
    } else if let Ok(id) = uuid::Uuid::parse_str(p.raw("user_id").trim()) {
        q.push(" AND parent=").push_bind(id.to_string());
    }
    for key in ["status", "payment_type", "order_type"] {
        if !p.raw(key).is_empty() {
            q.push(" AND ")
                .push(if key == "status" {
                    "effective_status"
                } else {
                    key
                })
                .push("=")
                .push_bind(p.raw(key));
        }
    }
    if owner.is_none() && !p.raw("keyword").is_empty() {
        let expr = format!("(?i){}", regex::escape(p.raw("keyword")));
        q.push(" AND (trade_no REGEXP ")
            .push_bind(expr.clone())
            .push(" OR email REGEXP ")
            .push_bind(expr.clone())
            .push(" OR name REGEXP ")
            .push_bind(expr)
            .push(")");
    }
    q
}

async fn list_on(
    store: &Store,
    db: &mut SqliteConnection,
    p: &ListParams<'_>,
    owner: Option<&str>,
) -> Result<Value> {
    let (page, size) = list_pagination(p, 1000);
    let limit = size.min(100);
    let total: i64 = filtered("SELECT count(*)", p, owner)
        .build_query_scalar()
        .fetch_one(&mut *db)
        .await?;
    let mut q = filtered("SELECT *", p, owner);
    q.push(" ORDER BY created_us DESC,id DESC LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind((page - 1) * limit);
    let rows = q.build_query_as::<Record>().fetch_all(db).await?;
    let items = rows
        .iter()
        .map(|r| match owner {
            Some(id) => r.member_dto(store, id),
            None => r.open(store),
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"items":items,"total":total,"page":page,"page_size":size,"pages":1+(total-1).max(0)/size}),
    )
}

pub(super) async fn detail(
    State(store): State<Store>,
    Path(id): Path<String>,
    actor: super::AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    actor
        .actor_on(&mut tx, super::ScopedPermission::PaymentRead)
        .await?;
    let id = order_id(&id)?;
    available(&mut tx).await?;
    let data = detail_on(&store, &mut tx, &id).await?;
    tx.commit().await?;
    Ok(success(data))
}

pub(super) fn order_id(raw: &str) -> Result<String> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|id| id.to_string())
        .map_err(|_| Error::Protected("", "Invalid id"))
}

async fn detail_on(store: &Store, db: &mut SqliteConnection, id: &str) -> Result<Value> {
    let order = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::OrderNotFound)?
        .open(store)?;
    let rows=sqlx::query_as::<_,Record>("SELECT * FROM payment_history_records WHERE kind='audit' AND parent=? ORDER BY created_us,id").bind(id).fetch_all(&mut *db).await?;
    let mut logs = rows
        .iter()
        .map(|r| r.open(store))
        .collect::<Result<Vec<_>>>()?;
    if let Some((at, event_id, log)) = cancel::audit(&mut *db, id).await? {
        let pos = rows.partition_point(|r| r.before(at, &event_id));
        logs.insert(pos, log);
    }
    Ok(json!({"order":order,"auditLogs":logs}))
}

pub(super) async fn admin_order(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Value> {
    let order = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::OrderCreate(
            axum::http::StatusCode::NOT_FOUND,
            "ORDER_NOT_FOUND",
            "order not found",
        ))?
        .open_internal(store)?;
    (order["id"].as_str() == Some(id) && order["user_id"].is_string())
        .then_some(order)
        .ok_or(Error::OrderUnavailable)
}
