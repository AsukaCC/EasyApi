use super::*;
use crate::user_directory::RebateOrder;
use futures_util::TryStreamExt;
use serde_json::Number;
use sqlx::{FromRow, Row, sqlite::SqliteRow};

// The recipient in the ledger is authoritative for pay-to-inviter accruals.
// Historical pay-to-invitee entries must not acquire a later inviter.
const JOINS: &str =
    " LEFT JOIN payment_history_records r ON r.kind='order' AND r.id=l.source_order_id
    LEFT JOIN admin_wallet_events w ON l.source_order_id IS NULL AND w.id=l.id
        AND w.user_id=l.source_user_id AND w.action='credit' AND w.created_at_us=l.created_us
    JOIN users e ON e.id=l.source_user_id
    LEFT JOIN user_affiliates profile ON profile.user_id=e.id
    LEFT JOIN users i ON i.id=CASE
        WHEN l.user_id<>l.source_user_id THEN l.user_id
        WHEN profile.inviter_bound_us IS NULL OR profile.inviter_bound_us<=l.created_us
        THEN profile.inviter_id END
    JOIN users recipient ON recipient.id=l.user_id
    LEFT JOIN order_cancellations c ON c.order_id=r.id AND r.status='PENDING'";

const STATUS: &str = "CASE WHEN w.id IS NOT NULL THEN 'COMPLETED' WHEN c.order_id IS NULL THEN r.status ELSE 'CANCELLED' END";
const METHOD: &str = "CASE WHEN w.id IS NOT NULL THEN 'admin_recharge' ELSE r.payment_type END";
const REFERENCE: &str = "coalesce(r.id,w.id)";

fn matching_rows() -> String {
    format!(
        " FROM user_affiliate_ledger l{JOINS}
        WHERE l.action='accrue' AND (r.id IS NOT NULL OR w.id IS NOT NULL)
        AND (?1 IS NULL OR l.created_us>=?1) AND (?2 IS NULL OR l.created_us<=?2)
        AND (?3 IS NULL OR (i.email IS NOT NULL AND i.email REGEXP ?3)
        OR (i.username IS NOT NULL AND i.username REGEXP ?3)
        OR (i.id IS NOT NULL AND i.id REGEXP ?3) OR e.id REGEXP ?3 OR recipient.id REGEXP ?3
        OR e.email REGEXP ?3 OR e.username REGEXP ?3 OR recipient.email REGEXP ?3
        OR recipient.username REGEXP ?3 OR ({REFERENCE}) REGEXP ?3 OR coalesce(r.trade_no,'') REGEXP ?3
        OR ({METHOD}) REGEXP ?3 OR ({STATUS}) REGEXP ?3
        OR (w.id IS NOT NULL AND ('管理员充值' REGEXP ?3 OR 'Admin recharge' REGEXP ?3)))"
    )
}

fn columns() -> String {
    format!("SELECT r.*, w.id AS admin_event_id, w.recharge_amount AS principal,
        ({METHOD}) AS recharge_method, l.created_us AS rebate_us,
        r.id AS order_id,r.trade_no AS out_trade_no,({STATUS}) AS order_status,
        coalesce(i.id,'') AS inviter_id,coalesce(i.email,'') AS inviter_email,
        coalesce(i.username,'') AS inviter_username,e.id AS invitee_id,e.email AS invitee_email,
        e.username AS invitee_username,recipient.id AS recipient_id,recipient.email AS recipient_email,
        recipient.username AS recipient_username,l.amount,l.reversed_amount,l.reserved_reversal_amount")
}

enum Recharge {
    Paid(Box<RebateOrder>),
    Manual(String),
}

impl<'r> FromRow<'r, SqliteRow> for Recharge {
    fn from_row(row: &'r SqliteRow) -> Result<Self, sqlx::Error> {
        if row
            .try_get::<Option<String>, _>("admin_event_id")?
            .is_some()
        {
            Ok(Self::Manual(row.try_get("principal")?))
        } else {
            RebateOrder::from_row(row).map(|order| Self::Paid(Box::new(order)))
        }
    }
}

impl Recharge {
    fn amounts(&self, store: &Store) -> Result<(Number, Option<Number>), Error> {
        match self {
            Self::Manual(principal) => Ok((amount(principal)?.number(), None)),
            Self::Paid(order) => {
                let (price, paid) = order.prices(store).map_err(|_| Error::Unavailable)?;
                Ok((price, Some(paid)))
            }
        }
    }
}

#[derive(sqlx::FromRow)]
struct Rebate {
    #[sqlx(flatten)]
    recharge: Recharge,
    admin_event_id: Option<String>,
    order_id: Option<String>,
    out_trade_no: Option<String>,
    order_status: String,
    recharge_method: String,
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
        let (price, paid) = self.recharge.amounts(store)?;
        let gross = amount(&self.amount)?;
        let reversed = amount(&self.reversed_amount)?;
        let recipient = if self.recipient_id == self.invitee_id {
            "invitee"
        } else {
            "inviter"
        };
        let mut item = json!({"order_id":self.order_id,"out_trade_no":self.out_trade_no,
            "inviter_id":self.inviter_id,"inviter_email":self.inviter_email,"inviter_username":self.inviter_username,
            "invitee_id":self.invitee_id,"invitee_email":self.invitee_email,"invitee_username":self.invitee_username,
            "recipient_id":self.recipient_id,"recipient_email":self.recipient_email,"recipient_username":self.recipient_username,
            "rebate_recipient":recipient,"order_amount":price,"pay_amount":paid,"rebate_amount":gross.number(),
            "reserved_reversal_points":amount(&self.reserved_reversal_amount)?.number(),
            "reversed_points":reversed.number(),"net_rebate_points":net(gross,reversed)?.number(),
            "payment_type":self.recharge_method,"order_status":self.order_status,"created_at":timestamp(self.rebate_us)?});
        if let Some(id) = self.admin_event_id {
            item["admin_event_id"] = id.into();
        }
        Ok(item)
    }
}

#[derive(sqlx::FromRow)]
struct OrderSortRow {
    ledger_id: String,
    #[sqlx(flatten)]
    recharge: Recharge,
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
    let mut keys: Vec<(Option<i128>, String)> = Vec::new();
    if field == "net_rebate_points" {
        let sql = format!("SELECT l.id,l.amount,l.reversed_amount{from}");
        let mut rows = sqlx::query_as::<_, (String, String, String)>(&sql)
            .bind(f.start)
            .bind(f.end)
            .bind(&f.pattern)
            .fetch(&mut *db);
        while let Some((id, gross, reversed)) = rows.try_next().await? {
            keys.push((Some(net(amount(&gross)?, amount(&reversed)?)?.units()), id));
        }
    } else {
        let sql = format!(
            "SELECT r.*,w.id AS admin_event_id,w.recharge_amount AS principal,l.id AS ledger_id{from}"
        );
        let mut rows = sqlx::query_as::<_, OrderSortRow>(&sql)
            .bind(f.start)
            .bind(f.end)
            .bind(&f.pattern)
            .fetch(&mut *db);
        while let Some(row) = rows.try_next().await? {
            let (price, paid) = row.recharge.amounts(store)?;
            let (value, scale) = if field == "pay_amount" {
                (paid, 2)
            } else {
                (Some(price), 8)
            };
            let units = value
                .map(|v| crate::groups::point_units(v.as_str(), scale))
                .transpose()
                .map_err(|_| Error::Unavailable)?;
            keys.push((units, row.ledger_id));
        }
    }
    keys.sort_unstable_by(|(x, a), (y, b)| {
        // No money was collected by the gateway for a manual credit.
        x.is_none()
            .cmp(&y.is_none())
            .then_with(|| if asc { x.cmp(y) } else { y.cmp(x) })
            .then_with(|| a.cmp(b))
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
            "order" => REFERENCE,
            "inviter" => "i.email",
            "invitee" => "e.email",
            "recipient" => "recipient.email",
            "rebate_amount" => "l.amount COLLATE promo_amount",
            "reversed_points" => "l.reversed_amount COLLATE promo_amount",
            "payment_type" => METHOD,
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
