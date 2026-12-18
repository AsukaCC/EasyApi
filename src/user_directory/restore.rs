use super::{Error, Result, detail};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(crate) fn normalized(email: &str) -> String {
    // Go's strings.ToLower uses simple Unicode mappings, not contextual expansions.
    email
        .trim()
        .chars()
        .filter_map(|c| c.to_lowercase().next())
        .collect()
}

pub(crate) fn bindable(subject: &str) -> bool {
    !subject.is_empty()
        && ![
            "@linuxdo-connect.invalid",
            "@oidc-connect.invalid",
            "@wechat-connect.invalid",
            "@dingtalk-connect.invalid",
        ]
        .iter()
        .any(|s| subject.ends_with(s))
}

pub(crate) async fn require_email_source(db: &mut SqliteConnection) -> Result<()> {
    let ready:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE singleton=1 AND (native_dispatch=1 OR EXISTS(SELECT 1 FROM legacy_email_identity_manifest e JOIN legacy_usage_manifest h USING(source_id) WHERE e.singleton=1 AND h.singleton=1)))").fetch_one(&mut *db).await?;
    if ready {
        Ok(())
    } else {
        Err(Error::UnknownOwners)
    }
}

pub(super) async fn apply(db: &mut SqliteConnection, actor: &str, id: &str) -> Result<Value> {
    let (email, archived): (String, bool) =
        sqlx::query_as("SELECT email,deleted_at IS NOT NULL FROM users WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(Error::NotFound)?;
    if !archived {
        return Err(Error::NotArchived);
    }
    require_email_source(db).await?;
    let subject = normalized(&email);
    let occupied:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE deleted_at IS NULL AND email=? COLLATE directory_email)").bind(&subject).fetch_one(&mut *db).await?;
    if occupied {
        return Err(Error::EmailExists);
    }
    let now: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
        .fetch_one(&mut *db)
        .await?;
    sqlx::query("UPDATE users SET deleted_at=NULL,updated_at=? WHERE id=?")
        .bind(&now)
        .bind(id)
        .execute(&mut *db)
        .await?;
    if bindable(&subject) {
        sqlx::query("INSERT INTO email_login_identities(subject,user_id,identity_id,verified_at,source) VALUES(?,?,?,?, 'admin_restore') ON CONFLICT(subject) DO NOTHING").bind(&subject).bind(id).bind(uuid::Uuid::now_v7().to_string()).bind(&now).execute(&mut *db).await?;
        let owner: String =
            sqlx::query_scalar("SELECT user_id FROM email_login_identities WHERE subject=?")
                .bind(&subject)
                .fetch_one(&mut *db)
                .await?;
        if owner != id {
            return Err(Error::EmailExists);
        }
    }
    sqlx::query("INSERT INTO user_restore_audit(actor_id,user_id,restored_at) VALUES(?,?,?)")
        .bind(actor)
        .bind(id)
        .bind(now)
        .execute(&mut *db)
        .await?;
    detail::read(db, id, true).await
}

pub(crate) fn email_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    normalized(a).cmp(&normalized(b))
}
