use crate::auth::keys::Keys;
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use std::{path::Path, sync::Arc, time::Duration};

// PostgreSQL uuid input accepts braces, omitted hyphens and hyphens after groups of four digits.
pub(crate) fn storage_uuid(id: &str) -> Option<String> {
    if !(32..=41).contains(&id.len()) {
        return None;
    }
    let s = id
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(id);
    if !s.split('-').all(|part| {
        !part.is_empty() && part.len() % 4 == 0 && part.bytes().all(|b| b.is_ascii_hexdigit())
    }) {
        return None;
    }
    uuid::Uuid::try_parse(&s.replace('-', ""))
        .ok()
        .map(|id| id.to_string())
}

#[derive(Clone)]
pub struct Store(
    pub(crate) SqlitePool,
    pub(crate) Arc<Keys>,
    pub(crate) crate::load::Activity,
    pub(crate) Arc<crate::settings::rate::Runtime>,
    pub(crate) Arc<crate::accounts::CatalogLoads>,
    pub(crate) Option<Arc<crate::auth::passkeys::Deployment>>,
    pub(crate) bool, // Release deployment requires an auth captcha provider.
    pub(crate) Arc<crate::accounts::ProbeFlights>,
    pub(crate) Arc<crate::gemini_config::Deployment>,
    pub(crate) Arc<crate::accounts::VertexTokenCache>,
    pub(crate) Arc<crate::accounts::ProbeFlights>, // OpenCode subscription groups
    pub(crate) Arc<crate::accounts::ProbeFlights>, // Ollama subscription groups
    pub(crate) Arc<crate::accounts::OpenAiSessions>,
    pub(crate) Arc<tokio::sync::Notify>, // Channel monitor settings changed.
    pub(crate) Arc<crate::accounts::UsageProbeTimes>,
    pub(crate) Arc<crate::accounts::grok_quota::import_probe::Queue>,
    pub(crate) Arc<crate::accounts::grok_quota::team::Limits>,
    pub(crate) Arc<crate::settings::risk_control::Runtime>,
    pub(crate) Arc<crate::auth::dingtalk::AppTokenCache>,
    pub(crate) crate::settings::gateway_policy::Runtime,
);

impl Store {
    /// Single private in-memory connection, with a new signing key unrelated to the staging DB.
    #[cfg(feature = "legacy-postgres")]
    pub async fn login_rehearsal() -> anyhow::Result<(Self, SqlitePool)> {
        let mut raw = zeroize::Zeroizing::new([0; 32]);
        getrandom::fill(raw.as_mut_slice())?;
        Self::memory_projection(Keys::from_root(&raw)?, false).await
    }

    /// For an unpublished candidate only. The caller supplies a fresh private key directory.
    #[cfg(feature = "legacy-postgres")]
    pub async fn candidate_projection(key: &Path) -> anyhow::Result<(Self, SqlitePool)> {
        anyhow::ensure!(!key.try_exists()?, "candidate requires a fresh signing key");
        let keys = Keys::open(key, true)?;
        let fingerprint = keys.fingerprint;
        let (store, pool) = Self::memory_projection(keys, true).await?;
        sqlx::query("INSERT INTO session_key_anchor VALUES(1,?)")
            .bind(fingerprint.as_slice())
            .execute(&pool)
            .await?;
        Ok((store, pool))
    }

    #[cfg(feature = "legacy-postgres")]
    async fn memory_projection(
        keys: Keys,
        allow_snapshot: bool,
    ) -> anyhow::Result<(Self, SqlitePool)> {
        let options = SqliteConnectOptions::new()
            .with_regexp()
            .collation("directory_email", crate::user_directory::email_cmp)
            .collation("promo_fold", crate::auth::promo::fold_cmp)
            .collation("promo_amount", crate::auth::promo::admin::compare_amount)
            .collation("directory_time", crate::user_directory::time_cmp)
            .collation("directory_wallet", crate::user_directory::wallet_cmp)
            .filename(":memory:")
            // :memory: keeps main private. SQLITE_OPEN_MEMORY also forces VACUUM INTO's output into RAM.
            .in_memory(!allow_snapshot)
            .foreign_keys(true)
            .pragma("temp_store", "MEMORY")
            .pragma("trusted_schema", "off");
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(options)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok((
            Self(
                pool.clone(),
                Arc::new(keys),
                Default::default(),
                Default::default(),
                Default::default(),
                None,
                crate::settings::captcha::action::required_from_env()?,
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
            ),
            pool,
        ))
    }

    pub async fn open(file: &Path) -> anyhow::Result<Self> {
        Self::open_with_key(file, None).await
    }

    pub async fn open_with_key(file: &Path, external_key: Option<&Path>) -> anyhow::Result<Self> {
        let mut deployment = crate::gemini_config::Deployment::default();
        deployment.url_allowlist.apply_env()?;
        let passkeys = crate::auth::passkeys::Deployment::from_env()?.map(Arc::new);
        let captcha_required = crate::settings::captcha::action::required_from_env()?;
        let default_key = file.with_added_extension("session-key");
        let options = SqliteConnectOptions::new()
            .with_regexp()
            .collation("directory_email", crate::user_directory::email_cmp)
            .collation("promo_fold", crate::auth::promo::fold_cmp)
            .collation("promo_amount", crate::auth::promo::admin::compare_amount)
            .collation("directory_time", crate::user_directory::time_cmp)
            .collation("directory_wallet", crate::user_directory::wallet_cmp)
            .filename(file)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(6))
            .connect_with(options)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let anchor: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT fingerprint FROM session_key_anchor WHERE singleton=1")
                .fetch_optional(&mut *tx)
                .await?;
        let keys = Keys::open(
            external_key.unwrap_or(&default_key),
            external_key.is_none() && anchor.is_none(),
        )?;
        if let Some(expected) = anchor {
            anyhow::ensure!(
                expected.as_slice() == keys.fingerprint,
                "signing key mismatch; restore the original key"
            );
        } else {
            sqlx::query("INSERT INTO session_key_anchor VALUES(1,?)")
                .bind(keys.fingerprint.as_slice())
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        crate::accounts::purge_retired_fields(&pool, &keys).await?;
        crate::accounts::weekly::backfill(&pool, &keys).await?;
        crate::accounts::tiers::backfill(&pool, &keys).await?;
        crate::accounts::subscription_deadline::backfill(&pool, &keys).await?;
        let policy = crate::settings::gateway_policy::Runtime::load(&pool).await?;
        let store = Self(
            pool,
            Arc::new(keys),
            Default::default(),
            Default::default(),
            Default::default(),
            passkeys,
            captcha_required,
            Default::default(),
            Arc::new(deployment),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            policy,
        );
        store.backfill_live_source_controllers().await?;
        Ok(store)
    }

    pub(crate) async fn installed(&self) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM installation)")
            .fetch_one(&self.0)
            .await
    }

    pub(crate) async fn create_installation(
        &self,
        email: &str,
        password_hash: &str,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        // Only an empty user directory is a native bootstrap. Existing users
        // (including archived users) keep their roles and dispatch provenance.
        let native: Option<bool> = sqlx::query_scalar(
            "INSERT INTO installation(singleton,native_dispatch)
             SELECT 1, NOT EXISTS(SELECT 1 FROM users)
             ON CONFLICT(singleton) DO NOTHING RETURNING native_dispatch",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some(create_admin) = native else {
            tx.rollback().await?;
            return Ok(false);
        };
        if create_admin {
            // 0009 seeded the original public group before the OpenAI-only
            // switch. Only initialize this seed on the first native install.
            sqlx::query(
                "UPDATE groups SET platform='openai' WHERE id=? AND name='default'
                 AND platform='anthropic' AND deleted_at IS NULL AND config='{}'
                 AND NOT EXISTS(SELECT 1 FROM personal_keys)",
            )
            .bind("00000000-0000-7000-8000-000000000001")
            .execute(&mut *tx)
            .await?;
            let concurrency = if self.8.simple_mode { 30 } else { 5 };
            sqlx::query("INSERT INTO users(id,email,password_hash,role,concurrency) VALUES(?,?,?,'admin',?)")
                .bind(uuid::Uuid::now_v7().to_string())
                .bind(email)
                .bind(password_hash)
                .bind(concurrency)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "legacy-postgres")]
    #[tokio::test]
    async fn rehearsal_stores_have_no_disk_path_or_shared_keys_or_users() {
        let (a, first) = Store::login_rehearsal().await.unwrap();
        let (b, second) = Store::login_rehearsal().await.unwrap();
        let path: String =
            sqlx::query_scalar("SELECT file FROM pragma_database_list WHERE name='main'")
                .fetch_one(&first)
                .await
                .unwrap();
        assert!(path.is_empty());
        assert!(a.1.fingerprint != b.1.fingerprint);
        sqlx::query("INSERT INTO users(id,email,role,password_hash) VALUES('fixture','test@example.test','user','unused')")
            .execute(&first).await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
            .fetch_one(&second)
            .await
            .unwrap();
        assert_eq!(n, 0);
    }

    #[tokio::test]
    async fn bootstrap_preserves_existing_users_and_sets_new_admin_capacity_by_mode() {
        for existing in [true, false] {
            for simple in [true, false] {
                let dir = tempfile::tempdir().unwrap();
                let mut store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
                Arc::get_mut(&mut store.8).unwrap().simple_mode = simple;
                if existing {
                    sqlx::query("INSERT INTO users(id,email,password_hash,role,deleted_at) VALUES('old','old@example.test','fixture','user','2025-01-01T00:00:00Z')")
                        .execute(&store.0).await.unwrap();
                }
                assert!(
                    store
                        .create_installation("new@example.test", "synthetic")
                        .await
                        .unwrap()
                );
                let (native, users, admins): (bool, i64, i64) = sqlx::query_as(
                    "SELECT native_dispatch,(SELECT count(*) FROM users),
                     (SELECT count(*) FROM users WHERE role='admin') FROM installation",
                )
                .fetch_one(&store.0)
                .await
                .unwrap();
                assert_eq!(
                    (native, users, admins),
                    (!existing, 1, i64::from(!existing))
                );
                if !existing {
                    let cap: i64 =
                        sqlx::query_scalar("SELECT concurrency FROM users WHERE role='admin'")
                            .fetch_one(&store.0)
                            .await
                            .unwrap();
                    assert_eq!(cap, if simple { 30 } else { 5 });
                }
            }
        }
    }

    #[tokio::test]
    async fn failed_admin_insert_rolls_back_marker() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("app.sqlite")).await.unwrap();
        sqlx::query("CREATE TRIGGER inject_failure BEFORE INSERT ON users BEGIN SELECT RAISE(ABORT,'test failure'); END").execute(&store.0).await.unwrap();
        assert!(
            store
                .create_installation("admin@example.test", "synthetic")
                .await
                .is_err()
        );
        assert!(!store.installed().await.unwrap());
    }
}
