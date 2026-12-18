use super::{Error, Result, detail, grants, restore};
use crate::auth::Subject;
use email_address::{EmailAddress, Options};
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

pub(crate) fn valid_email(s: &str) -> bool {
    s.len() <= 255
        && !s.contains('\0')
        && EmailAddress::parse_with_options(
            s,
            Options {
                allow_display_text: false,
                ..Options::default().with_required_tld()
            },
        )
        .is_ok()
}

pub(super) async fn hash_password(store: &crate::Store, raw: String) -> Result<String> {
    let password = zeroize::Zeroizing::new(raw);
    if password.chars().count() < 6 || password.len() > 72 {
        return Err(Error::BadUpdate);
    }
    let slot = store
        .2
        .admin_hash_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::Data)?;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        bcrypt::hash(password.as_bytes(), bcrypt::DEFAULT_COST)
    })
    .await
    .map_err(|_| Error::Data)?
    .map_err(|_| Error::Data)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    email: Option<String>,
    password: Option<String>,
    username: Option<String>,
    notes: Option<String>,
    role: Option<String>,
    status: Option<String>,
    concurrency: Option<i32>,
    rpm_limit: Option<i32>,
    allowed_groups: Option<Vec<Option<String>>>,
    group_rates: Option<BTreeMap<String, Option<Number>>>,
    // Accepted by the source DTO but deliberately not a wallet operation.
    #[serde(rename = "balance")]
    _balance: Option<Number>,
}

impl Update {
    pub(super) async fn prepare(&mut self, store: &crate::Store) -> Result<Option<String>> {
        self.email = self.email.take().filter(|s| !s.is_empty());
        self.role = self.role.take().filter(|s| !s.is_empty());
        self.status = self.status.take().filter(|s| !s.is_empty());
        if self.email.as_ref().is_some_and(|s| !valid_email(s))
            || self
                .username
                .as_ref()
                .is_some_and(|s| s.len() > 100 || s.contains('\0'))
            || self.notes.as_ref().is_some_and(|s| s.contains('\0'))
            || self
                .role
                .as_deref()
                .is_some_and(|v| !matches!(v, "user" | "admin"))
            || self
                .status
                .as_deref()
                .is_some_and(|v| !matches!(v, "active" | "disabled"))
            || self.rpm_limit.is_some_and(|n| n < 0)
            || self.concurrency.is_some_and(|n| n < 0)
        {
            return Err(Error::BadUpdate);
        }
        if self.group_rates.is_some() {
            return Err(Error::DeprecatedRates);
        }
        let Some(raw) = self.password.take().filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        hash_password(store, raw).await.map(Some)
    }

    pub(super) async fn apply(
        self,
        db: &mut SqliteConnection,
        actor: &Subject,
        id: &str,
        hash: Option<String>,
    ) -> Result<Value> {
        let (old_email, old_role, old_limit): (String, String, i64) = sqlx::query_as(
            "SELECT email,role,concurrency FROM users WHERE id=? AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::NotFound)?;
        let role = self.role.as_deref().unwrap_or(&old_role);
        if actor.id == id && role == "user" {
            return Err(Error::Protected("", "cannot demote yourself from admin"));
        }
        if role == "admin" && role != old_role {
            crate::proxies::require_admin_step_up(db, actor)
                .await
                .map_err(Error::StepUp)?;
        }
        if old_role == "admin" && self.status.as_deref() == Some("disabled") {
            return Err(Error::Protected(
                "ADMIN_DISABLE_FORBIDDEN",
                "cannot disable admin user; change the role to user first",
            ));
        }
        if old_role == "admin" && role != old_role {
            let other: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM users WHERE id<>? AND role='admin' AND status='active' AND deleted_at IS NULL)",
            ).bind(id).fetch_one(&mut *db).await?;
            if !other {
                return Err(Error::Protected(
                    "LAST_ADMIN_PROTECTED",
                    "cannot demote the last admin user",
                ));
            }
        }
        if self.email.is_none()
            && hash.is_none()
            && self.username.is_none()
            && self.notes.is_none()
            && self.role.is_none()
            && self.status.is_none()
            && self.concurrency.is_none()
            && self.rpm_limit.is_none()
            && self.allowed_groups.is_none()
        {
            return detail::read(db, id, true).await;
        }
        restore::require_email_source(db).await?;
        if let Some(email) = &self.email {
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM users WHERE id<>? AND deleted_at IS NULL AND email=? COLLATE directory_email)",
            ).bind(id).bind(email).fetch_one(&mut *db).await?;
            if taken {
                return Err(Error::EmailExists);
            }
        }
        let now:String=sqlx::query_scalar("UPDATE users SET email=coalesce(?,email),password_hash=coalesce(?,password_hash),username=coalesce(?,username),role=coalesce(?,role),status=coalesce(?,status),concurrency=coalesce(?,concurrency),rpm_limit=coalesce(?,rpm_limit),updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? RETURNING updated_at").bind(&self.email).bind(hash).bind(self.username).bind(&self.role).bind(self.status).bind(self.concurrency).bind(self.rpm_limit).bind(id).fetch_one(&mut *db).await?;
        if let Some(notes) = self.notes {
            sqlx::query("UPDATE user_directory_profiles SET notes=? WHERE user_id=?")
                .bind(notes)
                .bind(id)
                .execute(&mut *db)
                .await?;
        }
        let submitted = match self.allowed_groups {
            Some(raw) => Some(grants::replace(db, id, raw).await?),
            None => None,
        };
        sync_identity(
            db,
            id,
            &old_email,
            self.email.as_deref().unwrap_or(&old_email),
            &now,
        )
        .await?;
        let delta = self
            .concurrency
            .map_or(0, |limit| i64::from(limit) - old_limit);
        if old_role != role || delta != 0 {
            let code = if delta == 0 {
                None
            } else {
                let mut bytes = [0; 16];
                getrandom::fill(&mut bytes).map_err(|_| Error::Data)?;
                Some(hex::encode(bytes))
            };
            sqlx::query("INSERT INTO user_admin_edit_events(actor_id,user_id,changed_at,old_role,new_role,concurrency_delta,adjustment_code) VALUES(?,?,?,?,?,?,?)").bind(&actor.id).bind(id).bind(now).bind(&old_role).bind(role).bind(delta).bind(code).execute(&mut *db).await?;
        }
        let mut data = detail::read(db, id, true).await?;
        if let Some(ids) = submitted {
            data["allowed_groups"] = json!(ids)
        }
        Ok(data)
    }
}

async fn sync_identity(
    db: &mut SqliteConnection,
    id: &str,
    old: &str,
    new: &str,
    now: &str,
) -> Result<()> {
    replace_email_identity(db, id, old, new, now, "user_repo_update").await
}

pub(crate) async fn replace_email_identity(
    db: &mut SqliteConnection,
    id: &str,
    old: &str,
    new: &str,
    now: &str,
    source: &str,
) -> Result<()> {
    let old = restore::normalized(old);
    let new = restore::normalized(new);
    bind_identity(db, id, &new, now, source).await?;
    if old != new && restore::bindable(&old) {
        sqlx::query("DELETE FROM email_login_identities WHERE subject=? AND user_id=?")
            .bind(old)
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

pub(super) async fn bind_identity(
    db: &mut SqliteConnection,
    id: &str,
    subject: &str,
    now: &str,
    source: &str,
) -> Result<()> {
    if restore::bindable(subject) {
        sqlx::query("INSERT INTO email_login_identities(subject,user_id,identity_id,verified_at,source) VALUES(?,?,?,?,?) ON CONFLICT(subject) DO NOTHING").bind(subject).bind(id).bind(uuid::Uuid::now_v7().to_string()).bind(now).bind(source).execute(&mut *db).await?;
        let owner: String =
            sqlx::query_scalar("SELECT user_id FROM email_login_identities WHERE subject=?")
                .bind(subject)
                .fetch_one(&mut *db)
                .await?;
        if owner != id {
            return Err(Error::IdentityConflict);
        }
    }
    Ok(())
}
