use super::{
    AdminCredential, Error, Record, Result, ScopedPermission, Store, available, order_id, success,
};
use axum::{
    extract::{Path, State},
    response::Response,
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(in crate::user_directory) async fn archive(
    State(store): State<Store>,
    Path(raw): Path<String>,
    credential: AdminCredential,
) -> Result<Response> {
    let id = order_id(&raw)?;
    {
        let mut db = store.0.acquire().await?;
        credential
            .actor_on(&mut db, ScopedPermission::FullAccess)
            .await?;
        available(&mut db).await?;
        if !seen(&mut db, &id).await? {
            return Err(Error::OrderNotFound);
        }
    }
    // After waiting for the writer, recheck the actor, source and current order in the same transaction.
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    available(&mut tx).await?;
    archive_on(&store, &mut tx, &id, Actor::Admin(&actor)).await?;
    tx.commit().await?;
    Ok(success(json!({"message":"order deleted"})))
}

async fn seen(db: &mut SqliteConnection, id: &str) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM visible_payment_orders WHERE id=?)")
            .bind(id)
            .fetch_one(db)
            .await?,
    )
}

pub(super) enum Actor<'a> {
    Admin(&'a str),
    Owner(&'a str),
}
pub(super) async fn archive_on(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    actor: Actor<'_>,
) -> Result<()> {
    let order = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::OrderArchiveConflict(
            "CONFLICT",
            "order status changed; refresh and try again",
        ))?
        .open_internal(store)?;
    let (actor, kind) = match actor {
        Actor::Owner(uid) if order["user_id"].as_str() != Some(uid) => {
            return Err(Error::OtherOrder);
        }
        Actor::Owner(uid) => (uid, "user"),
        Actor::Admin(uid) => (uid, "admin"),
    };
    if order["status"] != "CANCELLED" {
        return Err(Error::Protected(
            "INVALID_STATUS",
            "only cancelled orders can be deleted",
        ));
    }
    let local = super::local_gateway_recharge(&order);
    let source = if local {
        "local"
    } else {
        archive_source(db, &order).await?
    };
    let now: DateTime<Utc> = std::time::SystemTime::now().into();
    sqlx::query("INSERT INTO payment_order_archives(id,order_id,actor_id,source_id,deleted_at,actor_kind,recover_on_payment) VALUES(?,?,?,?,?,?,?)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(id).bind(actor).bind(source).bind(now.to_rfc3339_opts(chrono::SecondsFormat::Micros,true)).bind(kind).bind(local).execute(&mut *db).await?;
    if local {
        let operator = if kind == "admin" {
            "admin".to_owned()
        } else {
            format!("user:{actor}")
        };
        let audit = json!({"id":uuid::Uuid::now_v7(),"order_id":id,"action":"ORDER_ARCHIVED","operator":operator,
            "detail":json!({"deleted_at":now}).to_string(),"created_at":now});
        store
            .store_payment_record(db, "audit", &audit, now.timestamp_micros(), None)
            .await
            .map_err(|_| Error::OrderUnavailable)?;
    }
    Ok(())
}

async fn archive_source<'a>(db: &mut SqliteConnection, order: &'a Value) -> Result<&'a str> {
    let policy = &order["__archive_v1"];
    let source = policy["source"]
        .as_str()
        .ok_or(Error::OrderArchiveUnavailable)?;
    let proven:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation i JOIN legacy_payment_order_manifest o USING(singleton) JOIN legacy_hold_manifest h USING(singleton) WHERE i.native_dispatch=0 AND o.source_id=? AND o.source_id=h.source_id)").bind(source).fetch_one(&mut *db).await?;
    if !proven {
        return Err(Error::OrderArchiveUnavailable);
    }
    match policy["inventory_status"].as_str() {
        Some("RESERVED") => {
            return Err(Error::OrderArchiveConflict(
                "ORDER_CANCELLATION_INCOMPLETE",
                "order inventory is still reserved",
            ));
        }
        Some("NONE" | "CONSUMED" | "RELEASED") => (),
        _ => return Err(Error::OrderArchiveUnavailable),
    }
    match policy.get("wallet_hold_id") {
        Some(Value::Null) => (),
        Some(Value::String(hold)) => {
            let owner = order["user_id"]
                .as_str()
                .ok_or(Error::OrderArchiveUnavailable)?;
            let released:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM current_order_wallet_holds WHERE id=? AND user_id=? AND status='released')").bind(hold).bind(owner).fetch_one(&mut *db).await?;
            if !released {
                return Err(Error::OrderArchiveConflict(
                    "ORDER_CANCELLATION_INCOMPLETE",
                    "order wallet hold has not been released",
                ));
            }
        }
        _ => return Err(Error::OrderArchiveUnavailable),
    }
    Ok(source)
}
