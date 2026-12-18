use super::{
    AdminCredential, Error, Result, ScopedPermission, Store,
    input::{Input, price},
    plan, ready, success,
};
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::Response,
};
use sqlx::{Sqlite, Transaction};

type Body = std::result::Result<Json<Input>, JsonRejection>;

async fn begin(
    store: &Store,
    credential: &AdminCredential,
) -> Result<Transaction<'static, Sqlite>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = credential
        .actor_on(&mut tx, ScopedPermission::PaymentPlansWrite)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &actor).await? {
        return Err(Error::Compliance);
    }
    ready(&mut tx).await?;
    Ok(tx)
}

pub(in crate::user_directory) async fn create(
    State(store): State<Store>,
    credential: AdminCredential,
    body: Body,
) -> Result<Response> {
    save(begin(&store, &credential).await?, None, body).await
}

pub(in crate::user_directory) async fn update(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(id): Path<String>,
    body: Body,
) -> Result<Response> {
    let id = super::super::payment_orders::order_id(&id)?;
    save(begin(&store, &credential).await?, Some(id), body).await
}

async fn save(mut tx: Transaction<'_, Sqlite>, id: Option<String>, body: Body) -> Result<Response> {
    let creating = id.is_none();
    let id = id.unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
    let Json(mut form) =
        body.map_err(|_| Error::Protected("", "Invalid request: invalid subscription plan"))?;
    form.validate(creating)?;
    let amount = form.price.as_ref().map(|n| price(n, false)).transpose()?;
    let original = form
        .original_price
        .as_ref()
        .map(|n| price(n, true))
        .transpose()?;
    let (current, frozen) = if creating {
        (None, 0)
    } else {
        sqlx::query_as::<_, (Option<i32>, i64)>(
            "SELECT stock_quantity,stock_frozen FROM admin_payment_plan_catalog WHERE id=?",
        )
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::PlanNotFound)?
    };
    let quantity = match form.stock_enabled {
        Some(false) => None,
        Some(true) => form.stock_quantity,
        None => current.map(|q| form.stock_quantity.unwrap_or(q)),
    };
    if quantity.is_some_and(|q| i64::from(q) < frozen) {
        return Err(Error::OrderArchiveConflict(
            "PLAN_STOCK_BELOW_FROZEN",
            "stock quantity cannot be lower than frozen stock",
        ));
    }
    let statement = if creating {
        "INSERT INTO managed_payment_plans(id,group_id,name,description,price,original_price,currency,validity_days,validity_unit,reset_card_count,reset_card_validity_days,features,product_name,for_sale,sort_order,stock_quantity,updated_us,created_us)
        VALUES(?1,?2,?3,coalesce(?4,''),?5,?6,coalesce(?7,''),?8,?9,coalesce(?10,0),?11,coalesce(?12,''),coalesce(?13,''),coalesce(?14,0),coalesce(?15,0),?16,?17,?17)"
    } else {
        "UPDATE managed_payment_plans SET group_id=coalesce(?2,group_id),name=coalesce(?3,name),description=coalesce(?4,description),
        price=coalesce(?5,price),original_price=coalesce(?6,original_price),currency=coalesce(?7,currency),validity_days=coalesce(?8,validity_days),
        validity_unit=coalesce(?9,validity_unit),reset_card_count=coalesce(?10,reset_card_count),reset_card_validity_days=coalesce(?11,reset_card_validity_days),
        features=coalesce(?12,features),product_name=coalesce(?13,product_name),for_sale=coalesce(?14,for_sale),sort_order=coalesce(?15,sort_order),
        stock_quantity=?16,updated_us=?17 WHERE id=?1"
    };
    let now: chrono::DateTime<chrono::Utc> = std::time::SystemTime::now().into();
    sqlx::query(statement)
        .bind(&id)
        .bind(form.group_id)
        .bind(form.name)
        .bind(form.description)
        .bind(amount)
        .bind(original)
        .bind(form.currency)
        .bind(form.validity_days)
        .bind(form.validity_unit)
        .bind(form.reset_card_count)
        .bind(form.reset_card_validity_days)
        .bind(form.features)
        .bind(form.product_name)
        .bind(form.for_sale)
        .bind(form.sort_order)
        .bind(quantity)
        .bind(now.timestamp_micros())
        .execute(&mut *tx)
        .await?;
    let row = sqlx::query("SELECT * FROM admin_payment_plan_catalog WHERE id=?")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    let mut response = success(plan(&row)?);
    if creating {
        *response.status_mut() = StatusCode::CREATED;
    }
    tx.commit().await?;
    Ok(response)
}

pub(in crate::user_directory) async fn delete(
    State(store): State<Store>,
    credential: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response> {
    let id = super::super::payment_orders::order_id(&raw)?;
    let mut tx = begin(&store, &credential).await?;
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM current_payment_orders o JOIN (
            SELECT id FROM legacy_order_inventory WHERE plan_id=?1
            UNION ALL SELECT order_id FROM subscription_order_holds WHERE plan_id=?1
        ) i ON i.id=o.id WHERE o.effective_status IN ('PENDING','PAID','RECHARGING')",
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    if pending > 0 {
        return Err(Error::PendingPlanOrders(pending));
    }
    let result = sqlx::query("DELETE FROM managed_payment_plans WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() == 0 {
        return Err(Error::PlanStorage);
    }
    tx.commit().await?;
    Ok(success(serde_json::json!({"message":"deleted"})))
}
