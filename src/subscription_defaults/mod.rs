//! Source-ordered default subscriptions of newly created users.
mod scheduled;
use crate::Store;
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
pub use scheduled::recover_jobs;
use serde::Deserialize;
use sqlx::{Connection, SqliteConnection};
use uuid::Uuid;

const NOTES: &str = "auto assigned by default user subscriptions setting";
const SIGNUP_NOTES: &str = "auto assigned by signup defaults";
const DAY: i64 = 86_400_000_000;
const LAST_EXPIRY: i64 = 4_102_444_799_000_000;
type Result<T> = std::result::Result<T, sqlx::Error>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    group_id: String,
    validity_days: i64,
}

pub(crate) fn valid_count(raw: &str) -> Option<usize> {
    let items: Vec<Item> = serde_json::from_str(raw).ok()?;
    items
        .iter()
        .all(|v| Uuid::parse_str(&v.group_id).is_ok() && (1..=36500).contains(&v.validity_days))
        .then_some(items.len())
}
pub(crate) async fn enqueue(
    db: &mut SqliteConnection,
    owner: &str,
    raw: &str,
    signup: bool,
) -> Result<()> {
    sqlx::query("INSERT INTO default_subscription_jobs(user_id,ordinal,group_id,validity_days,signup) SELECT ?1,key,value->>'group_id',value->>'validity_days',?3 FROM json_each(?2)").bind(owner).bind(raw).bind(signup).execute(db).await?;
    Ok(())
}
fn now_us() -> i64 {
    DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}

pub(crate) async fn drain(store: &Store, owner: &str, limit: usize, zone: Tz) -> Result<()> {
    for _ in 0..limit {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let next: Option<(i64,String,i64,bool)> = sqlx::query_as("SELECT ordinal,group_id,validity_days,signup FROM default_subscription_jobs WHERE user_id=? AND outcome IS NULL ORDER BY ordinal LIMIT 1").bind(owner).fetch_optional(&mut *tx).await?;
        let Some((ordinal, raw, days, signup)) = next else {
            break;
        };
        // A rejected entitlement write must undo the subscription as well as its receipt.
        let mut one = tx.begin().await?;
        let source = if signup {
            Source::Signup
        } else {
            Source::Default
        };
        let outcome = match grant(&mut one, owner, &raw, days, zone, source).await {
            Ok(outcome) => {
                one.commit().await?;
                outcome
            }
            Err(sqlx::Error::Database(e))
                if e.code()
                    .and_then(|v| v.parse::<i32>().ok())
                    .is_some_and(|n| n & 255 == 19) =>
            {
                one.rollback().await?;
                "write_rejected"
            }
            Err(e) => return Err(e),
        };
        sqlx::query("UPDATE default_subscription_jobs SET outcome=? WHERE user_id=? AND ordinal=?")
            .bind(outcome)
            .bind(owner)
            .bind(ordinal)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(())
}

pub(crate) async fn blocker(
    db: &mut SqliteConnection,
    owner: &str,
    platform: &str,
    now: i64,
) -> Result<Option<(String, i64)>> {
    // Historical OpenAI terms may use mixed case. They still block a second
    // grant, without making the archived group routable or granting other platforms.
    if !platform.eq_ignore_ascii_case("openai") {
        return Ok(None);
    }
    sqlx::query_as("SELECT s.id,s.expires_at_us FROM user_subscriptions s JOIN groups g ON g.id=s.group_id WHERE s.user_id=? AND s.status IN ('active','suspended') AND s.deleted_at IS NULL AND g.deleted_at IS NULL AND g.platform=? COLLATE NOCASE AND s.expires_at_us>? ORDER BY s.expires_at_us DESC,s.id LIMIT 1").bind(owner).bind(platform).bind(now).fetch_optional(db).await
}

pub(crate) enum Source<'a> {
    Default,
    Signup,
    FirstBind(&'a str),
    Redeem { id: &'a str, notes: &'a str },
}

pub(crate) async fn grant(
    db: &mut SqliteConnection,
    owner: &str,
    raw: &str,
    days: i64,
    zone: Tz,
    origin: Source<'_>,
) -> Result<&'static str> {
    let gid = match Uuid::parse_str(raw) {
        Ok(gid) => gid.to_string(),
        Err(_) if matches!(origin, Source::Signup) => return Ok("missing_group"),
        Err(_) => {
            return Err(sqlx::Error::Protocol(
                "invalid default grant group identifier".into(),
            ));
        }
    };
    let group: Option<(String, String, String)> = sqlx::query_as(
        "SELECT subscription_type,status,platform FROM managed_groups WHERE id=? AND deleted_at IS NULL",
    )
    .bind(&gid)
    .fetch_optional(&mut *db)
    .await?;
    let Some((kind, status, platform)) = group else {
        return Ok("missing_group");
    };
    if kind != "subscription" {
        return Ok("standard_group");
    }
    if status != "active" {
        return Ok("inactive_group");
    }
    let platform = platform.trim().to_lowercase();
    if platform.is_empty() {
        return Ok("missing_platform");
    }
    if !sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL)",
    )
    .bind(owner)
    .fetch_one(&mut *db)
    .await?
    {
        return Ok("missing_user");
    }
    let (kind, source, notes) = match origin {
        Source::Redeem { id, notes } => ("redeem_code", id.to_owned(), notes),
        Source::Signup => (
            "auth_default",
            format!("{owner}:{raw}:{SIGNUP_NOTES}"),
            SIGNUP_NOTES,
        ),
        Source::Default => ("default_subscription", format!("{owner}:{raw}"), NOTES),
        Source::FirstBind(provider) => (
            "auth_first_bind",
            format!("{owner}:{provider}:{raw}"),
            "auto assigned by first bind defaults",
        ),
    };
    let prev:Option<(String,bool)>=sqlx::query_as("SELECT p.status, EXISTS(SELECT 1 FROM user_subscriptions s WHERE s.id=p.activated_subscription_id AND s.deleted_at IS NULL AND s.user_id=p.user_id AND s.group_id=p.group_id) FROM pending_subscriptions p WHERE p.source_type=? AND p.source_id=? AND p.source_id<>''").bind(kind).bind(&source).fetch_optional(&mut *db).await?;
    if let Some((s, linked)) = prev {
        return Ok(if s == "PENDING" || (s == "ACTIVATED" && linked) {
            "reused"
        } else {
            "source_used"
        });
    }
    let now = now_us();
    let id = Uuid::now_v7().to_string();
    if let Some((block, expires)) = blocker(db, owner, &platform, now).await? {
        let queued:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pending_subscriptions WHERE user_id=? AND platform=? AND status='PENDING')").bind(owner).bind(&platform).fetch_one(&mut *db).await?;
        if queued {
            return Ok("platform_pending");
        }
        sqlx::query("INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,status,notes,created_at_us,updated_at_us,blocked_by,expected_activation_us) VALUES(?1,?2,?3,?4,?5,?11,?6,'PENDING',?7,?8,?8,?9,?10)").bind(id).bind(owner).bind(gid).bind(platform).bind(days).bind(source).bind(notes).bind(now).bind(block).bind(expires).bind(kind).execute(db).await?;
        return Ok("pending");
    }
    let sub = assign_term(
        db,
        Assignment {
            owner,
            gid: &gid,
            days,
            notes,
            assigned_by: None,
        },
        now,
        zone,
    )
    .await?;
    sqlx::query("INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,status,notes,created_at_us,updated_at_us,activated_subscription_id,activation_mode,activated_at_us) VALUES(?1,?2,?3,?4,?5,?10,?6,'ACTIVATED',?7,?8,?8,?9,'direct',?8)").bind(id).bind(owner).bind(gid).bind(platform).bind(days).bind(source).bind(notes).bind(now).bind(sub).bind(kind).execute(db).await?;
    Ok("direct")
}

pub(crate) struct Assignment<'a> {
    pub owner: &'a str,
    pub gid: &'a str,
    pub days: i64,
    pub notes: &'a str,
    pub assigned_by: Option<&'a str>,
}

fn term_expiry(prior: Option<i64>, now: i64, days: i64, zone: Tz) -> Result<i64> {
    let days = if days <= 0 { 30 } else { days.min(36500) };
    let base = prior.unwrap_or(now).max(now);
    if base >= LAST_EXPIRY {
        return Ok(LAST_EXPIRY);
    }
    // New grants use resetCardNow (UTC); renewal of an existing term uses AddDate
    // on the deployment's clock. Local noon stays noon across a DST change.
    if prior.is_some() {
        let local = DateTime::from_timestamp_micros(base)
            .ok_or_else(|| sqlx::Error::Protocol("invalid subscription clock".into()))?
            .with_timezone(&zone);
        let end = local
            .naive_local()
            .checked_add_days(chrono::Days::new(days as u64))
            .ok_or_else(|| sqlx::Error::Protocol("invalid subscription expiry".into()))?;
        Ok(crate::usage_history::wall(end, zone).min(LAST_EXPIRY))
    } else {
        Ok(base.saturating_add(days * DAY).min(LAST_EXPIRY))
    }
}

pub(crate) async fn assign_term(
    db: &mut SqliteConnection,
    input: Assignment<'_>,
    now: i64,
    zone: Tz,
) -> Result<String> {
    let Assignment {
        owner,
        gid,
        days,
        notes,
        assigned_by,
    } = input;
    let old:Option<(String,i64)>=sqlx::query_as("SELECT id, expires_at_us FROM user_subscriptions WHERE user_id=? AND group_id=? AND deleted_at IS NULL").bind(owner).bind(gid).fetch_optional(&mut *db).await?;
    let expires = term_expiry(old.as_ref().map(|x| x.1), now, days, zone)?;
    if let Some((id, prior)) = old {
        if prior <= now {
            let local = DateTime::from_timestamp_micros(now)
                .ok_or_else(|| sqlx::Error::Protocol("invalid subscription clock".into()))?
                .with_timezone(&zone);
            let midnight = crate::usage_history::midnight(local.date_naive(), zone);
            sqlx::query("UPDATE user_subscriptions SET starts_at_us=?1,daily_window_start_us=?2,weekly_window_start_us=?1,monthly_window_start_us=?1,daily_usage='0',weekly_usage='0',monthly_usage='0' WHERE id=?3").bind(now).bind(midnight).bind(&id).execute(&mut *db).await?;
        }
        sqlx::query("UPDATE user_subscriptions SET status='active',expires_at_us=?,updated_at_us=?, notes=CASE WHEN ?3='' THEN notes WHEN coalesce(notes,'')='' THEN ?3 ELSE notes||char(10)||?3 END WHERE id=?4").bind(expires).bind(now).bind(notes).bind(&id).execute(db).await?;
        return Ok(id);
    }
    let id = Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,assigned_at_us,notes,created_at_us,updated_at_us,assigned_by) VALUES(?1,?2,?3,?4,?5,?4,?6,?4,?4,?7)").bind(&id).bind(owner).bind(gid).bind(now).bind(expires).bind(notes).bind(assigned_by.filter(|s| !s.is_empty())).execute(db).await?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_term_uses_utc_and_reopened_term_uses_local_calendar_days() {
        let zone = chrono_tz::America::New_York;
        let noon = |s| DateTime::parse_from_rfc3339(s).unwrap().timestamp_micros();
        for (start, end) in [
            ("2026-03-07T12:00:00-05:00", "2026-03-08T12:00:00-04:00"),
            ("2026-10-31T12:00:00-04:00", "2026-11-01T12:00:00-05:00"),
        ] {
            let a = noon(start);
            let b = noon(end);
            assert_eq!(term_expiry(Some(a - 1), a, 1, zone).unwrap(), b);
            assert_eq!(term_expiry(None, a, 1, zone).unwrap(), a + DAY);
        }
    }
}
