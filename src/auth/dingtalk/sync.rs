use super::{Profile, provider::department_path};
use crate::{
    Store,
    auth::{Error, connect_identity::Provider},
};
use sqlx::SqliteConnection;
use std::time::Duration;

impl Store {
    // Called within the identity owner's transaction. Only committed work is visible to the worker.
    pub(in crate::auth) async fn enqueue_dingtalk_sync(
        &self,
        db: &mut SqliteConnection,
        id: &str,
        p: &Profile,
        signup: bool,
    ) {
        if self.queue_staff(db, id, p, signup).await.is_err() {
            self.log_warning(
                "auth.dingtalk",
                "Could not schedule profile synchronization",
            );
        }
    }

    async fn queue_staff(
        &self,
        db: &mut SqliteConnection,
        id: &str,
        p: &Profile,
        signup: bool,
    ) -> Result<(), Error> {
        let Some(fields) = self.dingtalk_sync_fields(db, &p.member_app).await? else {
            return Ok(());
        };
        let revision = uuid::Uuid::now_v7().to_string();
        let blob = self.archive_seal(
            &format!("dingtalk/sync/{revision}"),
            &serde_json::to_vec(p).map_err(|_| Error::Unavailable)?,
        )?;
        let placed=sqlx::query("INSERT INTO dingtalk_profile_sync(identity_id,revision,envelope)
            SELECT i.identity_id,?,? FROM dingtalk_oauth_identities i JOIN profile_identity_sources p USING(identity_id)
            WHERE i.lookup_tag=? AND p.user_id=? AND p.provider='dingtalk'
            ON CONFLICT(identity_id) DO UPDATE SET revision=excluded.revision,envelope=excluded.envelope")
            .bind(revision).bind(blob).bind(self.connect_identity_tag(Provider::Dingtalk,"dingtalk",&p.subject)).bind(id).execute(&mut *db).await?;
        if placed.rows_affected() == 1 && signup && fields.name.is_some() {
            let name = if p.nickname.is_empty() {
                &p.username
            } else {
                &p.nickname
            };
            if !name.is_empty() && name.chars().count() <= 100 {
                sqlx::query("UPDATE users SET username=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
                    .bind(name).bind(id).execute(db).await?;
            }
        }
        Ok(())
    }

    pub async fn run_dingtalk_profile_sync(&self) {
        loop {
            match self.dingtalk_sync_one().await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(_) => self.log_warning("auth.dingtalk", "Profile synchronization deferred"),
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }

    async fn dingtalk_sync_one(&self) -> Result<bool, Error> {
        let row:Option<(String,String,Vec<u8>)>=sqlx::query_as("SELECT identity_id,revision,envelope FROM dingtalk_profile_sync ORDER BY revision LIMIT 1")
            .fetch_optional(&self.0).await?;
        let Some((identity, revision, blob)) = row else {
            return Ok(false);
        };
        let profile = self
            .archive_open(&format!("dingtalk/sync/{revision}"), &blob)
            .ok()
            .and_then(|plain| serde_json::from_slice::<Profile>(&plain).ok());
        let Some(profile) = profile else {
            sqlx::query("DELETE FROM dingtalk_profile_sync WHERE identity_id=? AND revision=?")
                .bind(&identity)
                .bind(&revision)
                .execute(&self.0)
                .await?;
            self.log_warning(
                "auth.dingtalk",
                "Discarded an unreadable staff synchronization job",
            );
            return Ok(true);
        };
        let fields = self
            .dingtalk_sync_fields(&mut *self.0.acquire().await?, &profile.member_app)
            .await?;
        let mut path = None;
        if fields.as_ref().is_some_and(|f| f.dept.is_some()) && profile.sync_dept_id > 0 {
            if let Ok(cfg) = self.dingtalk_authorization().await
                && cfg.policy == "internal_only"
                && cfg.client_id == profile.member_app
            {
                path = tokio::time::timeout(
                    Duration::from_secs(30),
                    department_path(&cfg, &self.19, profile.sync_dept_id),
                )
                .await
                .ok()
                .and_then(Result::ok);
            }
            if path.is_none() {
                self.log_warning("auth.dingtalk", "Department lookup did not complete");
            }
        }
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        // Check for a newer job or an unbind while the corporate API request was running.
        let owner:Option<String>=sqlx::query_scalar("SELECT p.user_id FROM dingtalk_profile_sync j JOIN profile_identity_sources p USING(identity_id)
            JOIN users u ON u.id=p.user_id WHERE j.identity_id=? AND j.revision=? AND u.deleted_at IS NULL")
            .bind(&identity).bind(&revision).fetch_optional(&mut *tx).await?;
        if let Some(id) = owner
            && let Some(current) = self
                .dingtalk_sync_fields(&mut tx, &profile.member_app)
                .await?
        {
            for (key, value) in [
                (
                    current.name,
                    Some(profile.username.as_str()).filter(|v| !v.is_empty()),
                ),
                (
                    current.email,
                    Some(profile.email.as_str()).filter(|v| !v.is_empty()),
                ),
                (current.dept, path.as_deref()),
            ] {
                if let (Some(key), Some(value)) = (key, value)
                    && Self::sync_attribute_value(&mut tx, &id, &key, value)
                        .await
                        .is_err()
                {
                    self.log_warning(
                        "auth.dingtalk",
                        "Could not update a configured profile attribute",
                    );
                }
            }
        }
        sqlx::query("DELETE FROM dingtalk_profile_sync WHERE identity_id=? AND revision=?")
            .bind(identity)
            .bind(revision)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }
}
