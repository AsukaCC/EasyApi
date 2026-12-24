use super::{
    AdminReader, Amount, Error, Json, ListParams, Path, RawQuery, State, Store, Value, json,
    list_pagination, timestamp,
};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Receipt {
    id: String,
    user_id: String,
    bonus_amount: String,
    used_us: i64,
}

async fn page(
    db: &mut SqliteConnection,
    id: &str,
    page: i64,
    size: i64,
    reader: AdminReader,
) -> Result<Value, Error> {
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM promo_code_usages WHERE promo_code_id=?")
            .bind(id)
            .fetch_one(&mut *db)
            .await?;
    let rows:Vec<Receipt>=sqlx::query_as("SELECT id,user_id,bonus_amount,used_us FROM promo_code_usages WHERE promo_code_id=? ORDER BY id DESC LIMIT ? OFFSET ?")
        .bind(id).bind(size).bind((page-1)*size).fetch_all(&mut *db).await?;
    let mut users = if reader.restricted {
        Default::default()
    } else {
        let ids: Vec<_> = rows.iter().map(|r| &r.user_id).collect();
        crate::user_directory::subscription_users(db, &json!(ids).to_string())
            .await
            .map_err(|_| Error::Store)?
    };
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let amount = Amount::from_decimal_text(&r.bonus_amount).ok_or(Error::Store)?;
        let mut item = json!({"id":r.id,"promo_code_id":id,"user_id":r.user_id,"bonus_amount":amount.number(),"used_at":timestamp(r.used_us)?});
        if let Some(user) = users.remove(&r.user_id) {
            item["user"] = user;
        }
        items.push(item);
    }
    Ok(
        json!({"items":items,"page":page,"page_size":size,"total":total,"pages":1+(total-1).max(0)/size}),
    )
}

pub(super) async fn list(
    reader: AdminReader,
    State(store): State<Store>,
    Path(raw_id): Path<String>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>, Error> {
    let id = uuid::Uuid::parse_str(raw_id.trim())
        .map_err(|_| Error::InvalidId)?
        .to_string();
    let params = ListParams::parse(raw.as_deref().unwrap_or(""));
    let (number, size) = list_pagination(&params, 1000);
    let mut tx = store.0.begin().await?;
    let result = page(&mut tx, &id, number, size, reader).await?;
    tx.commit().await?;
    Ok(super::super::success(result))
}
