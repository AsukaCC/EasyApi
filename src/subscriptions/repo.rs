use super::*;
use serde::Serialize;
use sqlx::Row;
use std::collections::HashMap;

pub(super) async fn policy(db: &mut SqliteConnection, admin: bool, need_cards: bool) -> Result<()> {
    let (enabled, admin_only, pending, cards) =
        sqlx::query_as::<_, (bool, Option<bool>, bool, bool)>(
            "SELECT enabled,admin_only,pending_known,cards_known FROM subscription_read_policy",
        )
        .fetch_optional(db)
        .await?
        .ok_or(Error::Unproven)?;
    if !admin {
        if admin_only == Some(true) {
            return Err(auth::Error::BackendSelfService.into());
        }
        if !enabled {
            return Err(Error::Disabled);
        }
        if admin_only.is_none() {
            return Err(Error::Unproven);
        }
    }
    if !pending || (need_cards && !cards) {
        return Err(Error::Unproven);
    }
    Ok(())
}

#[derive(Default, Serialize)]
pub(super) struct Cards {
    available_count: i64,
    expired_count: i64,
    consumed_count: i64,
    next_expiry_at: Option<String>,
    expiry_breakdown: Vec<Expiry>,
}
#[derive(Serialize)]
struct Expiry {
    expires_at: String,
    count: i64,
}
async fn cards_on(
    db: &mut SqliteConnection,
    owner: &str,
    active: bool,
    now: i64,
    id: Option<&str>,
) -> Result<HashMap<String, Cards>> {
    let mut q = sqlx::QueryBuilder::new(
        "SELECT c.subscription_id,c.status,c.expires_us,count(*) FROM subscription_reset_cards c JOIN user_subscriptions s ON s.id=c.subscription_id AND s.user_id=c.user_id AND s.group_id=c.group_id WHERE s.deleted_at IS NULL AND c.user_id=",
    );
    q.push_bind(owner);
    if let Some(id) = id {
        q.push(" AND c.subscription_id=").push_bind(id);
    }
    if active {
        q.push(" AND s.status='active' AND s.expires_at_us>")
            .push_bind(now);
    }
    card_summaries(db, q, now).await
}

pub(super) async fn page_cards(
    db: &mut SqliteConnection,
    ids: &str,
    now: i64,
) -> Result<HashMap<String, Cards>> {
    let mut q = sqlx::QueryBuilder::new(
        "SELECT c.subscription_id,c.status,c.expires_us,count(*) FROM subscription_reset_cards c JOIN user_subscriptions s ON s.id=c.subscription_id AND s.user_id=c.user_id AND s.group_id=c.group_id WHERE c.subscription_id IN (SELECT value FROM json_each(",
    );
    q.push_bind(ids).push("))");
    card_summaries(db, q, now).await
}

async fn card_summaries(
    db: &mut SqliteConnection,
    mut q: sqlx::QueryBuilder<'_, sqlx::Sqlite>,
    now: i64,
) -> Result<HashMap<String, Cards>> {
    q.push(
        " GROUP BY c.subscription_id,c.status,c.expires_us ORDER BY c.subscription_id,c.expires_us",
    );
    let rows = q
        .build_query_as::<(String, String, i64, i64)>()
        .fetch_all(db)
        .await?;
    let mut sums = HashMap::<String, Cards>::new();
    for (id, status, expires, n) in rows {
        let s = sums.entry(id).or_default();
        match status.as_str() {
            "consumed" => s.consumed_count += n,
            "revoked" => (),
            "expired" => s.expired_count += n,
            "available" if expires <= now => s.expired_count += n,
            "available" => {
                let expires_at = stamp(expires)?;
                if s.next_expiry_at.is_none() {
                    s.next_expiry_at = Some(expires_at.clone());
                }
                s.available_count += n;
                s.expiry_breakdown.push(Expiry {
                    expires_at,
                    count: n,
                });
            }
            _ => return Err(Error::Storage),
        }
    }
    Ok(sums)
}

pub(super) fn single_day(start: i64, expires: i64, zone: Tz) -> Result<bool> {
    let next = time(start)?
        .with_timezone(&zone)
        .naive_local()
        .checked_add_days(chrono::Days::new(1))
        .ok_or(Error::Storage)?;
    Ok(expires <= crate::usage_history::wall(next, zone))
}

struct Term {
    start: i64,
    expires: i64,
    zone: Tz,
    now: DateTime<Utc>,
}
impl Term {
    fn stale(&self, key: &str, previous: Option<i64>) -> Result<bool> {
        let Some(prev) = previous else {
            return Ok(false);
        };
        let start = time(self.start)?;
        if key == "daily" {
            return Ok(!single_day(self.start, self.expires, self.zone)?
                && self.now.with_timezone(&self.zone).date_naive()
                    > time(prev)?.with_timezone(&self.zone).date_naive());
        }
        let midnight =
            crate::usage_history::midnight(start.with_timezone(&self.zone).date_naive(), self.zone);
        let anchor = if prev == midnight && prev < self.start {
            self.start
        } else {
            prev
        };
        let days = if key == "weekly" { 7 } else { 30 };
        Ok(anchor
            .checked_add(days * 86_400_000_000)
            .is_some_and(|next| next <= self.now.timestamp_micros() && next < self.expires))
    }
}

pub(super) async fn list(
    db: &mut SqliteConnection,
    owner: &str,
    lang: &str,
    active: bool,
    zone: Tz,
    now: DateTime<Utc>,
) -> Result<Value> {
    Ok(Value::Array(
        rows(db, owner, lang, active, zone, now, None)
            .await?
            .into_iter()
            .map(|r| r.panel)
            .collect(),
    ))
}

pub(super) async fn detail(
    db: &mut SqliteConnection,
    owner: &str,
    id: &str,
    lang: &str,
    zone: Tz,
    now: DateTime<Utc>,
) -> Result<Value> {
    rows(db, owner, lang, false, zone, now, Some(id))
        .await?
        .pop()
        .map(|r| r.panel)
        .ok_or(Error::Storage)
}

pub(super) struct MemberRow {
    pub(super) raw: sqlx::sqlite::SqliteRow,
    pub(super) panel: Value,
}

pub(super) async fn rows(
    db: &mut SqliteConnection,
    owner: &str,
    lang: &str,
    active: bool,
    zone: Tz,
    now: DateTime<Utc>,
    specific: Option<&str>,
) -> Result<Vec<MemberRow>> {
    let us = now.timestamp_micros();
    let mut q = sqlx::QueryBuilder::new(
        "SELECT s.*,g.name AS group_name FROM user_subscriptions s LEFT JOIN groups g ON g.id=s.group_id AND g.deleted_at IS NULL WHERE s.deleted_at IS NULL AND s.user_id=",
    );
    q.push_bind(owner);
    if let Some(id) = specific {
        q.push(" AND s.id=").push_bind(id);
    }
    if active {
        q.push(" AND s.status='active' AND s.expires_at_us>")
            .push_bind(us);
    }
    q.push(" ORDER BY s.created_at_us DESC,s.id");
    let rows = q.build().fetch_all(&mut *db).await?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let ids = rows
        .iter()
        .map(|r| r.try_get::<&str, _>("group_id"))
        .collect::<std::result::Result<std::collections::BTreeSet<_>, _>>()?;
    let groups = crate::groups::member_groups(db, &json!(ids).to_string(), lang)
        .await
        .map_err(|_| Error::Storage)?;
    let mut cards = cards_on(db, owner, active, us, specific).await?;
    let mut subs = Vec::new();
    for r in rows {
        let id: String = r.try_get("id")?;
        let gid: String = r.try_get("group_id")?;
        let status: &str = r.try_get("status")?;
        let status = if status == "active" && r.try_get::<i64, _>("expires_at_us")? <= us {
            "expired"
        } else {
            status
        };
        let mut data = term_dto(
            &r,
            owner,
            status,
            cards.remove(&id).unwrap_or_default(),
            zone,
            now,
            specific.is_none(),
        )?;
        if let Some(g) = groups.get(&gid) {
            data["group"] = g.clone();
        }
        subs.push(MemberRow {
            raw: r,
            panel: data,
        });
    }
    Ok(subs)
}

pub(super) fn term_dto(
    r: &sqlx::sqlite::SqliteRow,
    owner: &str,
    status: &str,
    cards: Cards,
    zone: Tz,
    now: DateTime<Utc>,
    normalize_windows: bool,
) -> Result<Value> {
    let term = Term {
        start: r.try_get("starts_at_us")?,
        expires: r.try_get("expires_at_us")?,
        zone,
        now,
    };
    let mut data = json!({"id":r.try_get::<&str,_>("id")?,"user_id":owner,"group_id":r.try_get::<&str,_>("group_id")?,"starts_at":stamp(term.start)?,"expires_at":stamp(term.expires)?,"status":status,"created_at":stamp(r.try_get("created_at_us")?)?,"updated_at":stamp(r.try_get("updated_at_us")?)?,"reset_cards":cards});
    for key in ["daily", "weekly", "monthly"] {
        let win = format!("{key}_window_start");
        let prev = r.try_get::<Option<i64>, _>(format!("{win}_us").as_str())?;
        // The list is display-normalized. The receipt returns the actual windows after the reset.
        let stale = normalize_windows && term.stale(key, prev)?;
        let value = if stale {
            0.into()
        } else {
            r.try_get::<&str, _>(format!("{key}_usage").as_str())?
                .parse::<serde_json::Number>()
                .map_err(|_| Error::Storage)?
        };
        data[&win] = json!(if stale {
            None
        } else {
            prev.map(stamp).transpose()?
        });
        data[format!("{key}_usage_usd")] = json!(value);
        data[format!("{key}_usage_points")] = json!(value);
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_resets_respect_calendar_days_manual_anchors_and_end_of_term() {
        let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().timestamp_micros();
        let start = at("2026-10-31T12:00:00-04:00");
        let initial_midnight = at("2026-10-31T00:00:00-04:00");
        let day = 86_400_000_000;
        let mut term = Term {
            start,
            expires: at("2026-11-01T12:00:00-05:00"),
            zone: chrono_tz::America::New_York,
            now: DateTime::from_timestamp_micros(start + 7 * day - 1).unwrap(),
        };
        assert_eq!(term.stale("daily", Some(start)).ok(), Some(false));
        term.expires += 1;
        assert_eq!(term.stale("daily", Some(start)).ok(), Some(true));
        term.expires = start + 7 * day;
        assert_eq!(
            term.stale("weekly", Some(initial_midnight)).ok(),
            Some(false)
        );
        term.now = DateTime::from_timestamp_micros(start + 7 * day).unwrap();
        assert_eq!(
            term.stale("weekly", Some(initial_midnight)).ok(),
            Some(false)
        );
        term.expires += 1;
        assert_eq!(
            term.stale("weekly", Some(initial_midnight)).ok(),
            Some(true)
        );
        assert_eq!(term.stale("weekly", Some(start + 1)).ok(), Some(false));
        term.expires = start + 31 * day;
        term.now = DateTime::from_timestamp_micros(start + 30 * day).unwrap();
        assert_eq!(term.stale("monthly", Some(start)).ok(), Some(true));
        assert_eq!(term.stale("monthly", None).ok(), Some(false));
    }
}
