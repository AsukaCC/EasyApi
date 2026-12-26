use super::*;
use crate::subscription_defaults::{Assignment, assign_term};
use sqlx::{Row, sqlite::SqliteRow};
use uuid::Uuid;

pub(super) const UNAVAILABLE: &str = "target subscription group is unavailable";

pub(super) async fn target_ready(
    db: &mut SqliteConnection,
    id: &str,
    gid: &str,
    us: i64,
) -> Result<bool> {
    let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM groups WHERE id=? AND deleted_at IS NULL AND subscription_type='subscription' AND status='active')").bind(gid).fetch_one(&mut *db).await?;
    if !valid {
        sqlx::query("UPDATE pending_subscriptions SET last_error=?,expected_activation_us=?,updated_at_us=? WHERE id=?").bind(UNAVAILABLE).bind(us+300_000_000).bind(us).bind(id).execute(db).await?;
    }
    Ok(valid)
}

pub(super) async fn fulfill(
    db: &mut SqliteConnection,
    p: &SqliteRow,
    mode: &str,
    forfeited: &[String],
    us: i64,
    zone: Tz,
) -> Result<(String, SqliteRow)> {
    let sub = assign_term(
        db,
        Assignment {
            owner: p.try_get("user_id")?,
            gid: p.try_get("group_id")?,
            days: p.try_get("validity_days")?,
            notes: p.try_get("notes")?,
            assigned_by: p.try_get("assigned_by")?,
        },
        us,
        zone,
    )
    .await?;
    grant_cards(db, p, &sub, us).await?;
    let updated=sqlx::query("UPDATE pending_subscriptions SET status='ACTIVATED',activated_subscription_id=?1,activation_mode=?2,forfeited_subscription_ids=?3,activated_at_us=?4,updated_at_us=?4,last_error='' WHERE id=?5 AND status='PENDING' RETURNING *, NULL AS group_name").bind(&sub).bind(mode).bind(json!(forfeited).to_string()).bind(us).bind(p.try_get::<&str,_>("id")?).fetch_one(db).await?;
    Ok((sub, updated))
}

fn source(raw: &str, fallback: &str, max: usize) -> String {
    let raw = raw.trim();
    let raw = if raw.is_empty() { fallback } else { raw };
    if raw.len() > max {
        Uuid::new_v5(&Uuid::nil(), raw.as_bytes()).to_string()
    } else {
        raw.to_owned()
    }
}

async fn grant_cards(
    db: &mut SqliteConnection,
    p: &sqlx::sqlite::SqliteRow,
    sub: &str,
    us: i64,
) -> Result<()> {
    let n: i64 = p.try_get("reset_card_count")?;
    if n <= 0 {
        return Ok(());
    }
    let days: i64 = p.try_get("reset_card_validity_days")?;
    if n > 1000 || days > 3650 {
        return Err(Error::InvalidGrant);
    }
    let kind = source(p.try_get("source_type")?, "pending_subscription", 40);
    let key = source(p.try_get("source_id")?, p.try_get("id")?, 128);
    let uid: &str = p.try_get("user_id")?;
    let gid: &str = p.try_get("group_id")?;
    CardGrant {
        sub,
        uid,
        gid,
        kind: &kind,
        source: &key,
        issuer: None,
        n,
        days: if days <= 0 { 30 } else { days },
    }
    .insert(db, us)
    .await?;
    Ok(())
}

pub(super) struct CardGrant<'a> {
    pub sub: &'a str,
    pub uid: &'a str,
    pub gid: &'a str,
    pub kind: &'a str,
    pub source: &'a str,
    pub issuer: Option<&'a str>,
    pub n: i64,
    pub days: i64,
}
impl CardGrant<'_> {
    pub(super) async fn insert(self, db: &mut SqliteConnection, us: i64) -> Result<u64> {
        let Self {
            sub,
            uid,
            gid,
            kind,
            source: key,
            issuer,
            n,
            days,
        } = self;
        let expires = us + days * 86_400_000_000;
        let mismatch:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscription_reset_cards WHERE source_type=? AND source_id=? AND subscription_id=? AND (user_id<>? OR group_id<>?))").bind(kind).bind(key).bind(sub).bind(uid).bind(gid).fetch_one(&mut *db).await?;
        if mismatch {
            return Err(Error::Unproven);
        }
        let batch = Uuid::now_v7().to_string();
        let mut issued = 0;
        for i in 0..n {
            issued+=sqlx::query("INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us,issued_by) VALUES(?1,?2,?3,?4,'available',?5,?6,?7,?8,?9,?10,?5,?5,?11) ON CONFLICT(source_type,source_id,subscription_id,grant_index) DO NOTHING").bind(Uuid::now_v7().to_string()).bind(sub).bind(uid).bind(gid).bind(us).bind(expires).bind(kind).bind(key).bind(&batch).bind(i).bind(issuer).execute(&mut *db).await?.rows_affected();
        }
        Ok(issued)
    }
}
