use super::*;
use crate::wallet::Amount;
use chrono::{DateTime, SecondsFormat, Utc};
mod wallet;

pub(super) fn unavailable() -> Error {
    Error::CancelDependency(
        "ORDER_CANCELLATION_UNAVAILABLE",
        "Order cancellation inputs have not been reconciled",
    )
}
fn stock_conflict() -> Error {
    Error::OrderArchiveConflict(
        "PLAN_INVENTORY_CONFLICT",
        "frozen subscription inventory cannot be reconciled",
    )
}

#[derive(Copy, Clone)]
enum Role<'a> {
    Admin(&'a AdminCredential),
    Member(&'a HeaderMap),
}
impl Role<'_> {
    async fn actor(self, s: &Store, db: &mut SqliteConnection) -> Result<String> {
        match self {
            Self::Admin(credential) => Ok(credential
                .actor_on(db, ScopedPermission::PaymentCancel)
                .await?),
            Self::Member(h) => super::member::subject(s, db, h).await,
        }
    }
}
pub(in crate::user_directory) async fn admin(
    State(s): State<Store>,
    Path(id): Path<String>,
    credential: AdminCredential,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    run(s, id, Role::Admin(&credential), zone).await
}
pub(in crate::user_directory) async fn member(
    State(s): State<Store>,
    Path(id): Path<String>,
    h: HeaderMap,
    zone: chrono_tz::Tz,
) -> Result<Response> {
    run(s, id, Role::Member(&h), zone).await
}

async fn load(
    s: &Store,
    db: &mut SqliteConnection,
    id: &str,
    actor: &str,
    role: Role<'_>,
) -> Result<Value> {
    available(db).await?;
    let row = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Error::OrderNotFound)?;
    let doc = row.open_internal(s)?;
    if matches!(role, Role::Member(_)) && doc["user_id"].as_str() != Some(actor) {
        return Err(Error::OtherOrder);
    }
    Ok(doc)
}

async fn run(s: Store, raw: String, role: Role<'_>, zone: chrono_tz::Tz) -> Result<Response> {
    let mut read = s.0.begin().await?;
    let actor = role.actor(&s, &mut read).await?;
    let id = match role {
        Role::Admin(_) => order_id(&raw),
        Role::Member(_) => super::member::parse_id(&raw),
    }?;
    let doc = load(&s, &mut read, &id, &actor, role).await?;
    if doc["status"] != "PENDING" {
        return Err(Error::Protected(
            "INVALID_STATUS",
            "order cannot be cancelled in current status",
        ));
    }
    read.commit().await?;

    use super::reconcile::Check;
    let local = local_gateway_recharge(&doc);
    let check = reconcile::check_before_closing(&s, &doc, zone).await;
    let mut tx = s.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = role.actor(&s, &mut tx).await?;
    let current = load(&s, &mut tx, &id, &actor, role).await?;
    if matches!(check, Ok(Some(Check::Paid | Check::PaidMismatch)))
        || ((local || current["status"] != "PENDING") && current["paid_at"].is_string())
    {
        return Ok(success(json!({"message":"already_paid"})));
    }
    let checked = check?;
    if current["status"] != "PENDING" {
        return Ok(success(json!({"message":"cancelled"})));
    }
    if current != doc {
        return Err(Error::OrderArchiveConflict(
            "CONFLICT",
            "order status changed; refresh and try again",
        ));
    }
    if local {
        let now = DateTime::<Utc>::from(std::time::SystemTime::now());
        let (operator, detail) = match role {
            Role::Admin(_) => ("admin".to_owned(), "admin cancelled order"),
            Role::Member(_) => (format!("user:{actor}"), "user cancelled order"),
        };
        let mut updated = current;
        updated["status"] = "CANCELLED".into();
        updated["updated_at"] = json!(now);
        s.save_fulfillment_record(&mut tx, &updated, "PENDING")
            .await?;
        let audit = json!({"id":uuid::Uuid::now_v7(),"order_id":id,"action":"ORDER_CANCELLED","operator":operator,"detail":json!({"detail":detail}).to_string(),"created_at":now});
        s.store_payment_record(&mut tx, "audit", &audit, now.timestamp_micros(), None)
            .await
            .map_err(|_| Error::OrderUnavailable)?;
        tx.commit().await?;
        return Ok(success(json!({"message":"cancelled"})));
    }
    let actor_kind = match role {
        Role::Admin(_) => "admin",
        Role::Member(_) => "user",
    };
    finish_imported(
        &s,
        &mut tx,
        &doc,
        checked,
        Disposition::Cancelled {
            actor: &actor,
            actor_kind,
        },
        std::time::SystemTime::now().into(),
    )
    .await?;
    tx.commit().await?;
    Ok(success(json!({"message":"cancelled"})))
}

pub(super) enum Disposition<'a> {
    Cancelled {
        actor: &'a str,
        actor_kind: &'static str,
    },
    Expired,
}

pub(super) async fn finish_imported(
    store: &Store,
    db: &mut SqliteConnection,
    doc: &Value,
    checked: Option<reconcile::Check>,
    disposition: Disposition<'_>,
    now: DateTime<Utc>,
) -> Result<()> {
    let id = doc["id"].as_str().ok_or_else(unavailable)?;
    // cancelCore also closes a pending order when querying its original
    // provider fails. Recheck that binding while holding the write lock.
    let has_binding = match checked {
        Some(
            reconcile::Check::Unpaid(key, instance) | reconcile::Check::QueryFailed(key, instance),
        ) => super::provider_binding::resolve(store, db, doc)
            .await?
            .is_some_and(|(provider, id)| provider == key && id == instance),
        _ => false,
    };
    let present = |key: &str| !doc[key].is_null() && doc[key] != "";
    let has_wallet_amount = wallet_amount_nonzero(doc)?;
    let wallet_only = doc["payment_type"] == "wallet"
        && doc["wallet_only"] == true
        && doc["pay_amount"]
            .as_number()
            .and_then(|n| Amount::from_decimal_text(n.as_str()))
            == Some(Amount::default())
        && has_wallet_amount
        && !present("payment_trade_no")
        && !present("provider_key")
        && !present("provider_instance_id");
    if present("paid_at")
        || present("completed_at")
        || (!has_binding
            && !wallet_only
            && (doc["payment_type"] != "" || present("payment_trade_no")))
    {
        return Err(Error::CancelDependency(
            "PAYMENT_PROVIDER_QUERY_UNAVAILABLE",
            "Payment provider verification is unavailable",
        ));
    }
    let owner = doc["user_id"].as_str().ok_or_else(unavailable)?;
    let proof = &doc["__archive_v1"];
    let source = proof["source"].as_str().ok_or_else(unavailable)?;
    if has_wallet_amount && !matches!(proof.get("wallet_hold_id"), Some(Value::String(_))) {
        return Err(unavailable());
    }
    let has_refund: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_payment_refunds WHERE order_id=?)")
            .bind(id)
            .fetch_one(&mut *db)
            .await?;
    if has_refund {
        return Err(unavailable());
    }
    let inv:Option<(Option<String>,String)>=sqlx::query_as("SELECT i.plan_id,i.inventory_status FROM current_order_inventory i JOIN legacy_stock_manifest m ON m.singleton=1 JOIN legacy_payment_order_manifest o ON o.singleton=m.singleton AND o.source_id=m.source_id WHERE i.id=? AND m.source_id=? AND m.orders=o.orders").bind(id).bind(source).fetch_optional(&mut *db).await?;
    let (plan, status) = inv.ok_or_else(unavailable)?;
    if plan.as_deref() != doc["plan_id"].as_str()
        || proof["inventory_status"].as_str() != Some(&status)
    {
        return Err(unavailable());
    }
    if let Some(plan) = &plan {
        let stock:Option<(i64,i64)>=sqlx::query_as("SELECT p.stock_frozen,(SELECT count(*) FROM current_order_inventory i WHERE i.plan_id=p.id AND i.inventory_status='RESERVED') FROM current_plan_stock p WHERE p.id=?").bind(plan).fetch_optional(&mut *db).await?;
        let (frozen, reserved) = stock.ok_or_else(stock_conflict)?;
        if status == "RESERVED" && (frozen <= 0 || frozen != reserved) {
            return Err(stock_conflict());
        }
    } else if status == "RESERVED" {
        return Err(stock_conflict());
    }
    let reserved = plan.as_deref().filter(|_| status == "RESERVED");
    let reason = match disposition {
        Disposition::Cancelled { actor, actor_kind } => {
            sqlx::query("INSERT INTO order_cancellations(id,order_id,source_id,actor_id,actor_kind,released_plan_id,created_us,created_at)
                VALUES(?,?,?,?,?,?,?,?)")
                .bind(uuid::Uuid::now_v7().to_string()).bind(id).bind(source).bind(actor)
                .bind(actor_kind).bind(reserved).bind(now.timestamp_micros())
                .bind(now.to_rfc3339_opts(SecondsFormat::Micros,true)).execute(&mut *db).await?;
            "cancelled"
        }
        Disposition::Expired => {
            if status == "CONSUMED" {
                return Err(stock_conflict());
            }
            let mut expired = doc.clone();
            if let Some(plan) = reserved {
                sqlx::query("INSERT INTO imported_subscription_stock_releases(order_id,plan_id,released_us) VALUES(?,?,?)")
                    .bind(id).bind(plan).bind(now.timestamp_micros()).execute(&mut *db).await?;
                expired["__archive_v1"]["inventory_status"] = "RELEASED".into();
            }
            expired["status"] = "EXPIRED".into();
            expired["updated_at"] = json!(now);
            store
                .save_fulfillment_record(db, &expired, "PENDING")
                .await?;
            "expired"
        }
    };
    match proof.get("wallet_hold_id") {
        Some(Value::Null) => {
            let unlinked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM current_order_wallet_holds WHERE purpose='subscription_order' AND reference_id=? AND status='held')").bind(id).fetch_one(&mut *db).await?;
            if unlinked {
                return Err(unavailable());
            }
        }
        Some(Value::String(hold)) => {
            wallet::release(db, doc, owner, hold, source, now.timestamp_micros(), reason).await?
        }
        _ => return Err(unavailable()),
    }
    Ok(())
}

fn wallet_amount_nonzero(doc: &Value) -> Result<bool> {
    match doc.get("wallet_amount") {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Number(value)) => Amount::from_decimal_text(value.as_str())
            .map(|amount| amount != Amount::default())
            .ok_or_else(unavailable),
        Some(Value::String(value)) => {
            Ok(Amount::canonical(value).ok_or_else(unavailable)? != Amount::default())
        }
        Some(_) => Err(unavailable()),
    }
}

pub(super) async fn audit(
    db: &mut SqliteConnection,
    order: &str,
) -> Result<Option<(i64, String, Value)>> {
    let row:Option<(String,String,String,String,i64)>=sqlx::query_as("SELECT id,actor_kind,actor_id,created_at,created_us FROM order_cancellations WHERE order_id=?").bind(order).fetch_optional(db).await?;
    Ok(row.map(|(id,kind,actor,stamp,us)|{
        let op=if kind=="admin" {"admin".into()}else{format!("user:{actor}")};
        let detail=json!({"detail":format!("{kind} cancelled order")}).to_string();
        let dto=json!({"id":id,"order_id":order,"action":"ORDER_CANCELLED","operator":op,"detail":detail,"created_at":stamp});
        (us,id,dto)
    }))
}
