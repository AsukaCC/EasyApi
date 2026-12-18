use super::*;
use crate::user_directory::RebateOrder;
use futures_util::TryStreamExt;

const JOINS: &str = " JOIN payment_history_records r ON r.kind='order' AND r.id=l.source_order_id
    JOIN users e ON e.id=l.source_user_id
    LEFT JOIN user_affiliates profile ON profile.user_id=e.id
    LEFT JOIN users i ON i.id=profile.inviter_id
    JOIN users recipient ON recipient.id=l.user_id
    LEFT JOIN order_cancellations c ON c.order_id=r.id AND r.status='PENDING'";

const STATUS: &str = "CASE WHEN c.order_id IS NULL THEN r.status ELSE 'CANCELLED' END";

fn matching_rows() -> String {
    format!(
        " FROM user_affiliate_ledger l{JOINS}
        WHERE l.action='accrue' AND l.source_order_id IS NOT NULL
        AND (?1 IS NULL OR l.created_us>=?1) AND (?2 IS NULL OR l.created_us<=?2)
        AND (?3 IS NULL OR (i.email IS NOT NULL AND i.email REGEXP ?3)
        OR (i.username IS NOT NULL AND i.username REGEXP ?3)
        OR e.email REGEXP ?3 OR e.username REGEXP ?3 OR recipient.email REGEXP ?3
        OR recipient.username REGEXP ?3 OR r.id REGEXP ?3 OR r.trade_no REGEXP ?3
        OR r.payment_type REGEXP ?3 OR ({STATUS}) REGEXP ?3)"
    )
}

fn columns() -> String {
    format!("SELECT r.*, l.created_us AS rebate_us,
        r.id AS order_id,r.trade_no AS out_trade_no,({STATUS}) AS order_status,
        coalesce(i.id,l.user_id) AS inviter_id,coalesce(i.email,'') AS inviter_email,
        coalesce(i.username,'') AS inviter_username,e.id AS invitee_id,e.email AS invitee_email,
        e.username AS invitee_username,recipient.id AS recipient_id,recipient.email AS recipient_email,
        recipient.username AS recipient_username,l.amount,l.reversed_amount,l.reserved_reversal_amount")
}

#[derive(sqlx::FromRow)]
struct Rebate {
    #[sqlx(flatten)]
    order: RebateOrder,
    order_id: String,
    out_trade_no: String,
    order_status: String,
    payment_type: String,
    inviter_id: String,
    inviter_email: String,
    inviter_username: String,
    invitee_id: String,
    invitee_email: String,
    invitee_username: String,
    recipient_id: String,
    recipient_email: String,
    recipient_username: String,
    amount: String,
    reversed_amount: String,
    reserved_reversal_amount: String,
    rebate_us: i64,
}

fn net(gross: Amount, reversed: Amount) -> Result<Amount, Error> {
    let mut value = gross;
    value
        .add(reversed.times_count(-1).ok_or(Error::Unavailable)?)
        .ok_or(Error::Unavailable)?;
    Ok(value.max(Amount::default()))
}

impl Rebate {
    fn item(self, store: &Store) -> Result<Value, Error> {
        let (price, paid) = self.order.prices(store).map_err(|_| Error::Unavailable)?;
        let gross = amount(&self.amount)?;
        let reversed = amount(&self.reversed_amount)?;
        let recipient = if self.recipient_id == self.invitee_id {
            "invitee"
        } else {
            "inviter"
        };
        Ok(
            json!({"order_id":self.order_id,"out_trade_no":self.out_trade_no,
            "inviter_id":self.inviter_id,"inviter_email":self.inviter_email,"inviter_username":self.inviter_username,
            "invitee_id":self.invitee_id,"invitee_email":self.invitee_email,"invitee_username":self.invitee_username,
            "recipient_id":self.recipient_id,"recipient_email":self.recipient_email,"recipient_username":self.recipient_username,
            "rebate_recipient":recipient,"order_amount":price,"pay_amount":paid,"rebate_amount":gross.number(),
            "reserved_reversal_points":amount(&self.reserved_reversal_amount)?.number(),
            "reversed_points":reversed.number(),"net_rebate_points":net(gross,reversed)?.number(),
            "payment_type":self.payment_type,"order_status":self.order_status,"created_at":timestamp(self.rebate_us)?}),
        )
    }
}

#[derive(sqlx::FromRow)]
struct OrderSortRow {
    ledger_id: String,
    #[sqlx(flatten)]
    order: RebateOrder,
}

async fn amount_page(
    db: &mut SqliteConnection,
    store: &Store,
    f: &Filter,
    field: &str,
    asc: bool,
    from: &str,
) -> Result<(i64, Vec<Rebate>), Error> {
    // The order prices are encrypted, and SQLite subtraction would convert ledger decimals to REAL.
    // Keep only the exact sort key and ledger ID; decode full output for the selected page.
    let mut keys: Vec<(i128, String)> = Vec::new();
    if field == "net_rebate_points" {
        let sql = format!("SELECT l.id,l.amount,l.reversed_amount{from}");
        let mut rows = sqlx::query_as::<_, (String, String, String)>(&sql)
            .bind(f.start)
            .bind(f.end)
            .bind(&f.pattern)
            .fetch(&mut *db);
        while let Some((id, gross, reversed)) = rows.try_next().await? {
            keys.push((net(amount(&gross)?, amount(&reversed)?)?.units(), id));
        }
    } else {
        let sql = format!("SELECT r.*,l.id AS ledger_id{from}");
        let mut rows = sqlx::query_as::<_, OrderSortRow>(&sql)
            .bind(f.start)
            .bind(f.end)
            .bind(&f.pattern)
            .fetch(&mut *db);
        while let Some(row) = rows.try_next().await? {
            let (price, paid) = row.order.prices(store).map_err(|_| Error::Unavailable)?;
            let (value, scale) = if field == "pay_amount" {
                (paid, 2)
            } else {
                (price, 8)
            };
            let units = crate::groups::point_units(value.as_str(), scale)
                .map_err(|_| Error::Unavailable)?;
            keys.push((units, row.ledger_id));
        }
    }
    keys.sort_unstable_by(|(x, a), (y, b)| {
        (if asc { x.cmp(y) } else { y.cmp(x) }).then_with(|| a.cmp(b))
    });
    let total = keys.len() as i64;
    let offset = ((f.page - 1) * f.size).min(total) as usize;
    let ids: Vec<_> = keys
        .into_iter()
        .skip(offset)
        .take(f.size as usize)
        .map(|(_, id)| id)
        .collect();
    let sql = format!(
        "{} FROM json_each(?) page JOIN user_affiliate_ledger l ON l.id=page.value{JOINS} ORDER BY page.key",
        columns()
    );
    let rows = sqlx::query_as(&sql)
        .bind(json!(ids).to_string())
        .fetch_all(db)
        .await?;
    Ok((total, rows))
}

async fn read(
    db: &mut SqliteConnection,
    store: &Store,
    f: &Filter,
    p: &ListParams<'_>,
) -> Result<Json<Value>, Error> {
    let field = p.raw("sort_by").trim();
    let asc = p.raw("sort_order") == "asc";
    let from = matching_rows();
    let (total, rows) = if matches!(field, "order_amount" | "pay_amount" | "net_rebate_points") {
        amount_page(db, store, f, field, asc, &from).await?
    } else {
        let column = match field {
            "order" => "r.id",
            "inviter" => "i.email",
            "invitee" => "e.email",
            "recipient" => "recipient.email",
            "rebate_amount" => "l.amount COLLATE promo_amount",
            "reversed_points" => "l.reversed_amount COLLATE promo_amount",
            "payment_type" => "r.payment_type",
            "order_status" => STATUS,
            _ => "l.created_us",
        };
        let direction = if asc { "ASC" } else { "DESC" };
        let total = sqlx::query_scalar(&format!("SELECT count(*){from}"))
            .bind(f.start)
            .bind(f.end)
            .bind(&f.pattern)
            .fetch_one(&mut *db)
            .await?;
        let sql = format!(
            "{}{from} ORDER BY {column} {direction} NULLS LAST,l.id LIMIT ?4 OFFSET ?5",
            columns()
        );
        let rows = sqlx::query_as(&sql)
            .bind(f.start)
            .bind(f.end)
            .bind(&f.pattern)
            .bind(f.size)
            .bind((f.page - 1) * f.size)
            .fetch_all(db)
            .await?;
        (total, rows)
    };
    Ok(f.response(
        total,
        rows.into_iter()
            .map(|row| row.item(store))
            .collect::<Result<_, _>>()?,
    ))
}

pub(in crate::affiliates) async fn rebates(
    State(store): State<Store>,
    _: AdminReader,
    Extension(zone): Extension<Tz>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>, Error> {
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let mut tx = store.0.begin().await?;
    let page = read(&mut tx, &store, &Filter::new(&p, zone), &p).await?;
    tx.commit().await?;
    Ok(page)
}
