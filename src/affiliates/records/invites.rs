use super::*;
use futures_util::TryStreamExt;
use std::collections::HashMap;

const MATCHES: &str = " FROM user_affiliates a JOIN users e ON e.id=a.user_id
    JOIN users i ON i.id=a.inviter_id JOIN user_affiliates parent ON parent.user_id=i.id
    WHERE (?1 IS NULL OR coalesce(a.inviter_bound_us,a.created_us)>=?1)
    AND (?2 IS NULL OR coalesce(a.inviter_bound_us,a.created_us)<=?2)
    AND (?3 IS NULL OR i.email REGEXP ?3 OR i.username REGEXP ?3 OR e.email REGEXP ?3
    OR e.username REGEXP ?3 OR i.id REGEXP ?3 OR e.id REGEXP ?3 OR parent.aff_code REGEXP ?3)";

async fn totals(
    db: &mut SqliteConnection,
    selected: &str,
) -> Result<HashMap<String, Amount>, Error> {
    let mut values: HashMap<String, Amount> = HashMap::new();
    let mut rows=sqlx::query_as::<_,(String,String)>("SELECT a.user_id,l.amount FROM json_each(?) p
        JOIN user_affiliates a ON a.user_id=p.value JOIN user_affiliate_ledger l
        ON l.source_user_id=a.user_id AND (l.user_id=a.inviter_id OR (l.user_id=a.user_id AND coalesce(a.inviter_bound_us,0)<=l.created_us)) AND l.action='accrue'")
        .bind(selected).fetch(db);
    while let Some((id, raw)) = rows.try_next().await? {
        values
            .entry(id)
            .or_default()
            .add(amount(&raw)?)
            .ok_or(Error::Unavailable)?;
    }
    Ok(values)
}

#[derive(sqlx::FromRow)]
struct Invite {
    inviter_id: String,
    inviter_email: String,
    inviter_username: String,
    invitee_id: String,
    invitee_email: String,
    invitee_username: String,
    aff_code: String,
    bound: i64,
}

impl Invite {
    fn item(self, total: Amount) -> Result<Value, Error> {
        Ok(
            json!({"inviter_id":self.inviter_id,"inviter_email":self.inviter_email,
            "inviter_username":self.inviter_username,"invitee_id":self.invitee_id,
            "invitee_email":self.invitee_email,"invitee_username":self.invitee_username,
            "aff_code":self.aff_code,"created_at":timestamp(self.bound)?,"total_rebate":total.number()}),
        )
    }
}

async fn by_rebate(
    db: &mut SqliteConnection,
    f: &Filter,
    asc: bool,
) -> Result<(i64, Vec<String>), Error> {
    // SQLite SUM coerces decimal text to floating point. Stream each invitee's entries together.
    let sql = format!("WITH matched AS (SELECT a.user_id,a.inviter_id,a.inviter_bound_us{MATCHES})
        SELECT m.user_id,l.amount FROM matched m LEFT JOIN user_affiliate_ledger l
        ON l.source_user_id=m.user_id AND (l.user_id=m.inviter_id OR (l.user_id=m.user_id AND coalesce(m.inviter_bound_us,0)<=l.created_us)) AND l.action='accrue'
        ORDER BY m.user_id");
    let mut scores: Vec<(String, Amount)> = Vec::new();
    let mut rows = sqlx::query_as::<_, (String, Option<String>)>(&sql)
        .bind(f.start)
        .bind(f.end)
        .bind(&f.pattern)
        .fetch(db);
    while let Some((id, raw)) = rows.try_next().await? {
        if scores.last().is_none_or(|(last, _)| last != &id) {
            scores.push((id, Amount::default()));
        }
        if let Some(raw) = raw {
            let (_, sum) = scores.last_mut().expect("current invitee");
            sum.add(amount(&raw)?).ok_or(Error::Unavailable)?;
        }
    }
    scores.sort_unstable_by(|(a, x), (b, y)| {
        (if asc { x.cmp(y) } else { y.cmp(x) }).then_with(|| a.cmp(b))
    });
    let total = scores.len() as i64;
    let offset = ((f.page - 1) * f.size).min(total) as usize;
    let ids = scores
        .into_iter()
        .skip(offset)
        .take(f.size as usize)
        .map(|(id, _)| id)
        .collect();
    Ok((total, ids))
}

async fn invite_page(
    db: &mut SqliteConnection,
    f: &Filter,
    p: &ListParams<'_>,
) -> Result<Json<Value>, Error> {
    let asc = p.raw("sort_order") == "asc";
    let sort = p.raw("sort_by").trim();
    let (total, ids) = if sort == "total_rebate" {
        by_rebate(db, f, asc).await?
    } else {
        let field = match sort {
            "inviter" => "i.email",
            "invitee" => "e.email",
            "aff_code" => "parent.aff_code",
            _ => "coalesce(a.inviter_bound_us,a.created_us)",
        };
        let direction = if asc { "ASC" } else { "DESC" };
        let total = sqlx::query_scalar(&format!("SELECT count(*){MATCHES}"))
            .bind(f.start)
            .bind(f.end)
            .bind(&f.pattern)
            .fetch_one(&mut *db)
            .await?;
        let sql = format!(
            "SELECT a.user_id{MATCHES} ORDER BY {field} {direction} NULLS LAST,a.user_id LIMIT ?4 OFFSET ?5"
        );
        let ids = sqlx::query_scalar(&sql)
            .bind(f.start)
            .bind(f.end)
            .bind(&f.pattern)
            .bind(f.size)
            .bind((f.page - 1) * f.size)
            .fetch_all(&mut *db)
            .await?;
        (total, ids)
    };
    let selected = json!(ids).to_string();
    let mut amounts = totals(db, &selected).await?;
    let rows=sqlx::query_as::<_,Invite>("SELECT i.id inviter_id,i.email inviter_email,i.username inviter_username,
        e.id invitee_id,e.email invitee_email,e.username invitee_username,parent.aff_code,coalesce(a.inviter_bound_us,a.created_us) bound
        FROM json_each(?) p JOIN user_affiliates a ON a.user_id=p.value JOIN users e ON e.id=a.user_id
        JOIN users i ON i.id=a.inviter_id JOIN user_affiliates parent ON parent.user_id=i.id ORDER BY p.key")
        .bind(selected).fetch_all(db).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let total = amounts.remove(&row.invitee_id).unwrap_or_default();
        items.push(row.item(total)?);
    }
    Ok(f.response(total, items))
}

pub(in crate::affiliates) async fn invites(
    State(store): State<Store>,
    _: AdminReader,
    Extension(zone): Extension<Tz>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>, Error> {
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let mut tx = store.0.begin().await?;
    let page = invite_page(&mut tx, &Filter::new(&p, zone), &p).await?;
    tx.commit().await?;
    Ok(page)
}
