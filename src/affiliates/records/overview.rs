use super::*;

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
        AND (l.user_id=a.user_id OR (l.user_id=i.user_id AND coalesce(i.inviter_bound_us,0)<=l.created_us)))) rebated
        FROM user_affiliates a JOIN users u ON u.id=a.user_id WHERE a.user_id=?")
        .bind(id).fetch_optional(&mut *db).await?;
    let Some(row) = row else { return Ok(None) };
    let rate = policy::read(db)
        .await?
        .effective_rate(row.aff_rebate_rate_percent.as_deref());
    let available = crate::wallet::available_affiliate_quota(db, id, &row.aff_quota, Some(now))
        .await
        .map_err(|_| Error::Unavailable)?;
    Ok(Some(
        json!({"user_id":id,"email":row.email,"username":row.username,"aff_code":row.aff_code,
        "rebate_rate_percent":rate.number(),"invited_count":row.aff_count,"rebated_invitee_count":row.rebated,
        "available_quota":available.max(Amount::default()).number(),"history_quota":amount(&row.aff_history_quota)?.number()}),
    ))
}
