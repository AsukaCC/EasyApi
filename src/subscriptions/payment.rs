use super::{activate::CardGrant, pending, repo};
use crate::{
    Store,
    subscription_defaults::{Assignment, assign_term, blocker},
    wallet::{HoldSettlement, settle_subscription_hold},
};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Acquire, Row, Sqlite, SqliteConnection, Transaction, sqlite::SqliteRow};
use uuid::Uuid;

#[derive(Deserialize)]
struct Entitlement {
    user_id: String,
    subscription_group_id: String,
    subscription_days: i64,
    subscription_reset_card_count: i64,
    subscription_reset_card_validity_days: i64,
}

impl Entitlement {
    async fn reconcile_cards(
        &self,
        db: &mut SqliteConnection,
        order: &str,
        sub: &str,
        issued: i64,
    ) -> Result<()> {
        let owner = &self.user_id;
        let group = &self.subscription_group_id;
        let count = self.subscription_reset_card_count;
        let days = self.subscription_reset_card_validity_days;
        let conflict:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscription_reset_cards WHERE source_type='payment_order' AND source_id=? AND (user_id<>? OR group_id<>? OR subscription_id<>? OR grant_index>=?))")
            .bind(order).bind(owner).bind(group).bind(sub).bind(count).fetch_one(&mut *db).await?;
        ensure!(!conflict, "conflicting historical card grant");
        if count > 0 {
            issued
                .checked_add(days * 86_400_000_000)
                .context("invalid card expiry")?;
            CardGrant {
                sub,
                uid: owner,
                gid: group,
                kind: "payment_order",
                source: order,
                issuer: None,
                n: count,
                days,
            }
            .insert(db, issued)
            .await
            .map_err(|_| anyhow::anyhow!("cannot reconcile payment reset cards"))?;
        }
        Ok(())
    }
    // A platform can have only one waiting grant per user. A direct grant writes
    // the subscription and its source receipt under the caller's write lock.
    async fn insert_grant(
        &self,
        db: &mut SqliteConnection,
        order: &str,
        now: i64,
        zone: Tz,
    ) -> Result<Option<SqliteRow>> {
        let owner = &self.user_id;
        let group = &self.subscription_group_id;
        let days = self.subscription_days;
        let count = self.subscription_reset_card_count;
        let card_days = self.subscription_reset_card_validity_days;
        let platform:String=sqlx::query_scalar("SELECT lower(trim(platform)) FROM groups WHERE id=? AND deleted_at IS NULL AND status='active' AND subscription_type='subscription'")
                .bind(group).fetch_optional(&mut *db).await?.context("subscription group unavailable")?;
        ensure!(!platform.is_empty(), "missing subscription platform");
        let note = format!("payment order {order}");
        let waiting = blocker(db, owner, &platform, now).await?;
        let sub = if waiting.is_none() {
            Some(
                assign_term(
                    db,
                    Assignment {
                        owner,
                        gid: group,
                        days,
                        notes: &note,
                        assigned_by: None,
                    },
                    now,
                    zone,
                )
                .await?,
            )
        } else {
            None
        };
        let (blocked, expected) = waiting.unzip();
        Ok(sqlx::query("INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,notes,reset_card_count,reset_card_validity_days,
                blocked_by,expected_activation_us,status,activated_subscription_id,activation_mode,activated_at_us,created_at_us,updated_at_us)
                VALUES(?1,?2,?3,?4,?5,'payment_order',?6,?7,?8,?9,?10,?11,CASE WHEN ?12 IS NULL THEN 'PENDING' ELSE 'ACTIVATED' END,
                ?12,CASE WHEN ?12 IS NULL THEN '' ELSE 'direct' END,CASE WHEN ?12 IS NOT NULL THEN ?13 END,?13,?13) ON CONFLICT(user_id,platform) WHERE status='PENDING' DO NOTHING RETURNING *,NULL AS group_name")
                .bind(Uuid::now_v7().to_string()).bind(owner).bind(group).bind(&platform).bind(days).bind(order).bind(note).bind(count).bind(card_days)
                .bind(blocked).bind(expected).bind(sub).bind(now).fetch_optional(db).await?)
    }
}

impl Store {
    /// Apply the rights of a locally held, paid wallet order inside its fulfillment transaction.
    pub async fn fulfill_subscription_entitlement(
        &self,
        tx: &mut Transaction<'_, Sqlite>,
        order: &str,
        zone: Tz,
    ) -> Result<Value> {
        let mut guard = tx.begin().await?;
        match self.grant_paid_order(&mut guard, order, zone).await {
            Ok(v) => {
                guard.commit().await?;
                Ok(v)
            }
            Err(e) => {
                guard.rollback().await?;
                Err(e)
            }
        }
    }

    async fn grant_paid_order(
        &self,
        tx: &mut Transaction<'_, Sqlite>,
        order: &str,
        zone: Tz,
    ) -> Result<Value> {
        let (doc, hold) = self.held_order_document(tx, order).await?;
        let terms: Entitlement =
            serde_json::from_value(doc).context("missing order entitlement snapshot")?;
        let owner = &terms.user_id;
        let group = &terms.subscription_group_id;
        let days = terms.subscription_days;
        let count = terms.subscription_reset_card_count;
        let card_days = terms.subscription_reset_card_validity_days;
        ensure!(
            days > 0 && (0..=1000).contains(&count) && (1..=3650).contains(&card_days),
            "invalid order entitlement snapshot"
        );
        repo::require_payment_records(tx)
            .await
            .map_err(|_| anyhow::anyhow!("subscription records unavailable"))?;
        let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        let existing=sqlx::query("SELECT *,NULL AS group_name FROM pending_subscriptions WHERE source_type='payment_order' AND source_id=?")
            .bind(order).fetch_optional(&mut **tx).await?;
        let fresh = existing.is_none();
        let row = if let Some(row) = existing {
            ensure!(
                row.try_get::<&str, _>("user_id")? == owner
                    && row.try_get::<&str, _>("group_id")? == group
                    && row.try_get::<i64, _>("validity_days")? == days
                    && row.try_get::<i64, _>("reset_card_count")? == count
                    && row.try_get::<i64, _>("reset_card_validity_days")? == card_days,
                "conflicting payment entitlement"
            );
            row
        } else {
            let already_settled: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM subscription_hold_settlements WHERE hold_id=?)",
            )
            .bind(&hold)
            .fetch_one(&mut **tx)
            .await?;
            ensure!(!already_settled, "settled order has no grant receipt");
            terms
                .insert_grant(tx, order, now, zone)
                .await?
                .context("a pending subscription already exists for this platform")?
        };
        let result = match row.try_get::<&str, _>("status")? {
            "ACTIVATED" => {
                let sub: &str = row
                    .try_get::<Option<&str>, _>("activated_subscription_id")?
                    .context("missing activated subscription")?;
                let issued = row
                    .try_get::<Option<i64>, _>("activated_at_us")?
                    .context("missing activation timestamp")?;
                let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_subscriptions WHERE id=? AND user_id=? AND group_id=?)")
                    .bind(sub).bind(owner).bind(group).fetch_one(&mut **tx).await?;
                ensure!(valid, "activated subscription mismatch");
                CardGrant {
                    sub,
                    uid: owner,
                    gid: group,
                    kind: "payment_order",
                    source: order,
                    issuer: None,
                    n: count,
                    days: card_days,
                }
                .insert(tx, issued)
                .await
                .map_err(|_| anyhow::anyhow!("cannot reconcile payment reset cards"))?;
                json!({"activation_status":"active"})
            }
            "PENDING" => {
                json!({"activation_status":"pending","pending_subscription":pending::dto(&row).map_err(|_|anyhow::anyhow!("invalid pending subscription"))?})
            }
            _ => anyhow::bail!("subscription grant source already used"),
        };
        settle_subscription_hold(tx, order, &hold, HoldSettlement::Capture).await?;
        if fresh {
            let audit = json!({"id":Uuid::now_v7().to_string(),"order_id":order,"action":"SUBSCRIPTION_ASSIGNED","operator":"system",
                "detail":json!({"groupID":group,"validityDays":days,"recoveredFromNote":false}).to_string(),
                "created_at":DateTime::<Utc>::from_timestamp_micros(now).context("invalid assignment clock")?.to_rfc3339()});
            self.store_payment_record(tx, "audit", &audit, now, None)
                .await?;
        }
        Ok(result)
    }
}

/// Returns None if the platform already has a queued grant. On success the
/// boolean identifies recovery from the legacy order note for the audit log.
pub(crate) async fn fulfill_imported_payment_grant(
    db: &mut SqliteConnection,
    doc: &Value,
    has_audit: bool,
    zone: Tz,
) -> Result<Option<bool>> {
    let order = doc["id"].as_str().context("missing payment order")?;
    let mut terms = Entitlement::deserialize(doc)?;
    terms.subscription_days = match terms.subscription_days {
        ..=0 => 30,
        days => days.min(36500),
    };
    if terms.subscription_reset_card_validity_days <= 0 {
        terms.subscription_reset_card_validity_days = 30;
    }
    let owner = &terms.user_id;
    let group = &terms.subscription_group_id;
    let count = terms.subscription_reset_card_count;
    let days = terms.subscription_reset_card_validity_days;
    ensure!(
        (0..=1000).contains(&count) && (1..=3650).contains(&days),
        "invalid subscription grant"
    );

    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let receipt = sqlx::query(
        "SELECT * FROM pending_subscriptions WHERE source_type='payment_order' AND source_id=?",
    )
    .bind(order)
    .fetch_optional(&mut *db)
    .await?;
    let row = if let Some(row) = receipt {
        row
    } else {
        let existing: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT id,starts_at_us,coalesce(notes,'') FROM user_subscriptions
             WHERE user_id=? AND group_id=? AND deleted_at IS NULL",
        )
        .bind(owner)
        .bind(group)
        .fetch_optional(&mut *db)
        .await?;
        let note = format!("payment order {order}");
        if let Some((sub, start, _)) =
            existing.filter(|(_, _, notes)| notes.lines().any(|line| line.trim() == note))
        {
            terms
                .reconcile_cards(db, order, &sub, start.min(now))
                .await?;
            return Ok(Some(true));
        }
        ensure_no_cards(db, order).await?;
        if has_audit {
            ensure!(
                count == 0,
                "subscription for audited reset cards cannot be identified"
            );
            return Ok(Some(false));
        }
        let Some(row) = terms.insert_grant(db, order, now, zone).await? else {
            return Ok(None);
        };
        row
    };
    ensure!(
        row.try_get::<&str, _>("user_id")? == owner
            && row.try_get::<&str, _>("group_id")? == group
            && row.try_get::<i64, _>("validity_days")? == terms.subscription_days,
        "conflicting subscription grant"
    );
    let status = row.try_get::<&str, _>("status")?;
    let recorded_count = row.try_get::<i64, _>("reset_card_count")?;
    if recorded_count == 0 && count > 0 {
        if status == "PENDING" {
            // Older grants could record the term before the order's promised cards.
            sqlx::query("UPDATE pending_subscriptions SET reset_card_count=?,reset_card_validity_days=?,updated_at_us=? WHERE id=?")
            .bind(count).bind(days).bind(now).bind(row.try_get::<&str,_>("id")?).execute(&mut *db).await?;
        }
    } else {
        ensure!(
            recorded_count == count
                && (count == 0 || row.try_get::<i64, _>("reset_card_validity_days")? == days),
            "conflicting order card snapshot"
        );
    }
    match status {
        "PENDING" => ensure_no_cards(db, order).await?,
        "ACTIVATED" => {
            let sub = row
                .try_get::<Option<&str>, _>("activated_subscription_id")?
                .context("missing activated subscription")?;
            let issued = row
                .try_get::<Option<i64>, _>("activated_at_us")?
                .context("missing activation time")?;
            let valid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_subscriptions WHERE id=? AND user_id=? AND group_id=? AND deleted_at IS NULL)")
                .bind(sub).bind(owner).bind(group).fetch_one(&mut *db).await?;
            ensure!(valid, "activated subscription mismatch");
            terms.reconcile_cards(db, order, sub, issued).await?;
        }
        _ => anyhow::bail!("inactive grant"),
    }
    Ok(Some(false))
}

async fn ensure_no_cards(db: &mut SqliteConnection, order: &str) -> Result<()> {
    let issued: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscription_reset_cards WHERE source_type='payment_order' AND source_id=?)")
        .bind(order).fetch_one(db).await?;
    ensure!(!issued, "order already has issued cards");
    Ok(())
}
