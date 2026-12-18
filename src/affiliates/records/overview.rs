use super::*;
use futures_util::TryStreamExt;

#[derive(sqlx::FromRow)]
struct Overview {
    email: String,
    username: String,
    aff_code: String,
    aff_count: i64,
    aff_quota: String,
    aff_history_quota: String,
    aff_rebate_rate_percent: Option<String>,
    rebated: i64,
}

pub(super) async fn user_overview(
    db: &mut SqliteConnection,
    id: &str,
    now: i64,
) -> Result<Option<Value>, Error> {
    let row = sqlx::query_as::<_, Overview>("SELECT u.email,u.username,a.aff_code,a.aff_count,a.aff_quota,
        a.aff_history_quota,a.aff_rebate_rate_percent,
        (SELECT count(*) FROM user_affiliates i WHERE i.inviter_id=a.user_id AND EXISTS
        (SELECT 1 FROM user_affiliate_ledger l WHERE l.source_user_id=i.user_id AND l.action='accrue'
        AND l.user_id IN (a.user_id,i.user_id))) rebated
        FROM user_affiliates a JOIN users u ON u.id=a.user_id WHERE a.user_id=?")
        .bind(id).fetch_optional(&mut *db).await?;
    let Some(row) = row else { return Ok(None) };
    let rate = match row.aff_rebate_rate_percent {
        Some(raw) => raw
            .parse()
            .ok()
            .and_then(|n| policy::fixed(&n, true))
            .ok_or(Error::Unavailable)?,
        None => policy::read(db).await?.rate,
    };
    let mut available = amount(&row.aff_quota)?;
    let mut entries = sqlx::query_as::<_, (bool, String, String, String)>(
        "SELECT coalesce(frozen_until_us<=?2,0),amount,reversed_amount,reserved_reversal_amount
         FROM user_affiliate_ledger WHERE user_id=?1 AND action='accrue'
         AND (frozen_until_us<=?2 OR reserved_reversal_amount COLLATE promo_amount > '0.00000000')",
    )
    .bind(id)
    .bind(now)
    .fetch(&mut *db);
    while let Some((matured, gross, reversed, reserve)) = entries.try_next().await? {
        if matured {
            let net = amount(&gross)?.units() - amount(&reversed)?.units();
            let net = Amount::from_units(net.max(0)).ok_or(Error::Unavailable)?;
            available.add(net).ok_or(Error::Unavailable)?;
        }
        let reserve = amount(&reserve)?.max(Amount::default());
        available
            .add(reserve.times_count(-1).ok_or(Error::Unavailable)?)
            .ok_or(Error::Unavailable)?;
    }
    Ok(Some(
        json!({"user_id":id,"email":row.email,"username":row.username,"aff_code":row.aff_code,
        "rebate_rate_percent":rate.number(),"invited_count":row.aff_count,"rebated_invitee_count":row.rebated,
        "available_quota":available.max(Amount::default()).number(),"history_quota":amount(&row.aff_history_quota)?.number()}),
    ))
}
