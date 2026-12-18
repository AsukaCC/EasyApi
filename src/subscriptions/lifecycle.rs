use super::*;
use axum::extract::Path;

const CONFLICT: Error = Error::Rejected(
    StatusCode::CONFLICT,
    "SUBSCRIPTION_RESTORE_CONFLICT",
    "subscription already exists for this user and group",
);

#[derive(sqlx::FromRow)]
struct Term {
    user_id: String,
    group_id: String,
    status: String,
    expires_at_us: i64,
    deleted_at: Option<i64>,
    platform: Option<String>,
}

impl Term {
    async fn load(db: &mut SqliteConnection, id: &str) -> Result<Self> {
        sqlx::query_as("SELECT s.user_id,s.group_id,s.status,s.expires_at_us,s.deleted_at,g.platform
             FROM user_subscriptions s LEFT JOIN groups g ON g.id=s.group_id AND g.deleted_at IS NULL
             WHERE s.id=?").bind(id).fetch_optional(db).await?.ok_or(admin::NOT_FOUND)
    }

    async fn revoke(&self, db: &mut SqliteConnection, id: &str, now: i64) -> Result<()> {
        if self.deleted_at.is_some() {
            return Err(admin::NOT_FOUND);
        }
        let platform = self
            .platform
            .as_deref()
            .ok_or(Error::Rejected(
                StatusCode::NOT_FOUND,
                "GROUP_NOT_FOUND",
                "group not found",
            ))?
            .trim()
            .to_lowercase();
        sqlx::query("UPDATE user_subscriptions SET deleted_at=?1,updated_at_us=?1 WHERE id=?2")
            .bind(now)
            .bind(id)
            .execute(&mut *db)
            .await?;
        if !platform.is_empty() {
            let next =
                crate::subscription_defaults::blocker(db, &self.user_id, &platform, now).await?;
            let (blocker, end) = next.map_or((None, now), |(id, end)| (Some(id), end));
            sqlx::query("UPDATE pending_subscriptions SET blocked_by=?,expected_activation_us=?,updated_at_us=? WHERE user_id=? AND platform=? AND status='PENDING'").bind(blocker).bind(end).bind(now).bind(&self.user_id).bind(platform).execute(db).await?;
        }
        Ok(())
    }

    async fn restore(&self, db: &mut SqliteConnection, id: &str, now: i64) -> Result<(i64, &str)> {
        let revoked = self.deleted_at.ok_or(Error::Rejected(
            StatusCode::CONFLICT,
            "SUBSCRIPTION_NOT_REVOKED",
            "subscription is not revoked",
        ))?;
        let platform = self
            .platform
            .as_deref()
            .ok_or(CONFLICT)?
            .trim()
            .to_lowercase();
        if crate::subscription_defaults::blocker(db, &self.user_id, &platform, now)
            .await?
            .is_some()
        {
            return Err(CONFLICT);
        }
        let conflict:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pending_subscriptions
               WHERE user_id=?1 AND platform=?2 AND status='PENDING')
            OR EXISTS(SELECT 1 FROM user_subscriptions WHERE user_id=?1 AND group_id=?3 AND deleted_at IS NULL)").bind(&self.user_id).bind(platform).bind(&self.group_id).fetch_one(&mut *db).await?;
        if conflict {
            return Err(CONFLICT);
        }
        let status = if self.status == "active" && self.expires_at_us <= now {
            "expired"
        } else {
            &self.status
        };
        sqlx::query(
            "UPDATE user_subscriptions SET deleted_at=NULL,status=?,updated_at_us=? WHERE id=?",
        )
        .bind(status)
        .bind(now)
        .bind(id)
        .execute(db)
        .await?;
        Ok((revoked, status))
    }
}

struct Event<'a> {
    actor: &'a str,
    term: &'a str,
    action: &'static str,
    at: i64,
    revoked: i64,
    old: &'a str,
    new: &'a str,
}

impl Event<'_> {
    async fn save(self, db: &mut SqliteConnection) -> Result<()> {
        sqlx::query("INSERT INTO subscription_admin_events(actor_id,subscription_id,action,at_us,revoked_at_us,old_status,new_status) VALUES(?,?,?,?,?,?,?)")
            .bind(self.actor).bind(self.term).bind(self.action).bind(self.at).bind(self.revoked).bind(self.old).bind(self.new).execute(db).await?;
        Ok(())
    }
}

pub(super) async fn handler<const RESTORE: bool>(
    State((store, zone)): State<(Store, Tz)>,
    credential: crate::auth::scoped::AdminCredential,
    Path(raw): Path<String>,
) -> Result<Json<Value>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    use crate::auth::scoped::ScopedPermission;
    let permission = if RESTORE {
        ScopedPermission::SubscriptionRestore
    } else {
        ScopedPermission::SubscriptionRevoke
    };
    let access = admin::authorize_mutation(&mut tx, &credential, permission).await?;
    let id = admin::canonical(&raw).ok_or(Error::InvalidId)?;
    repo::policy(&mut tx, true, true).await?;
    let data = apply::<RESTORE>(&mut tx, &access.actor, &id, zone, access.projection).await?;
    tx.commit().await?;
    Ok(ok(data))
}

pub(super) async fn apply<const RESTORE: bool>(
    db: &mut SqliteConnection,
    actor: &str,
    id: &str,
    zone: Tz,
    projection: admin::Projection,
) -> Result<Value> {
    let term = Term::load(db, id).await?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let (action, revoked, status, data) = if RESTORE {
        let (revoked, status) = term.restore(db, id, now).await?;
        (
            "restore",
            revoked,
            status,
            admin::read_detail(db, id, zone, projection).await?,
        )
    } else {
        term.revoke(db, id, now).await?;
        (
            "revoke",
            now,
            term.status.as_str(),
            json!({"message":"Subscription revoked successfully"}),
        )
    };
    Event {
        actor,
        term: id,
        action,
        at: now,
        revoked,
        old: &term.status,
        new: status,
    }
    .save(db)
    .await?;
    Ok(data)
}
