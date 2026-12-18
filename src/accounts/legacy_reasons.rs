#[cfg(all(test, feature = "legacy-postgres"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reasons_are_private_bound_to_the_source_and_verified_before_use() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(&directory.path().join("db")).await.unwrap();
        let source = uuid::Uuid::now_v7();
        let account = uuid::Uuid::now_v7();
        let mut tx = store.0.begin().await.unwrap();
        sqlx::query("INSERT INTO legacy_account_creation_times VALUES(?,0)")
            .bind(account.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO legacy_account_creation_manifest VALUES(1,?,1)")
            .bind(source.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let reason = r#"{"error_message":"synthetic window","until_unix":42}"#;
        store
            .archive_account_reasons(&mut tx, source, account, "synthetic error", reason)
            .await
            .unwrap();
        let sealed: Vec<u8> = sqlx::query_scalar("SELECT envelope FROM legacy_account_reasons")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert!(!sealed.windows(9).any(|s| s == b"synthetic"));
        assert_eq!(
            read(&mut tx, &store.1, source, account).await.ok().unwrap(),
            ("synthetic error".into(), reason.into())
        );
        let other = uuid::Uuid::now_v7();
        assert_eq!(
            read(&mut tx, &store.1, other, account).await.ok().unwrap(),
            Default::default()
        );
        sqlx::query("UPDATE legacy_account_creation_manifest SET source_id=?")
            .bind(other.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(read(&mut tx, &store.1, other, account).await.is_err());
    }
}
use super::{Result, crypto};
#[cfg(feature = "legacy-postgres")]
use crate::Store;
use crate::auth::keys::Keys;
use sqlx::SqliteConnection;
use uuid::Uuid;

fn context(source: Uuid, account: Uuid) -> String {
    format!("legacy-account-reasons/{source}/{account}")
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    keys: &Keys,
    source: Uuid,
    account: Uuid,
) -> Result<(String, String)> {
    let sealed:Option<Vec<u8>>=sqlx::query_scalar(
        "SELECT r.envelope FROM legacy_account_reasons r JOIN legacy_account_creation_manifest m ON m.source_id=? WHERE r.account_id=?")
        .bind(source.to_string()).bind(account.to_string()).fetch_optional(db).await?;
    match sealed {
        Some(bytes) => crypto::open_json(keys, &context(source, account), &bytes),
        None => Ok(Default::default()),
    }
}

#[cfg(feature = "legacy-postgres")]
impl Store {
    pub async fn archive_account_reasons(
        &self,
        db: &mut SqliteConnection,
        source: Uuid,
        account: Uuid,
        error: &str,
        reason: &str,
    ) -> anyhow::Result<()> {
        let raw = zeroize::Zeroizing::new(serde_json::to_vec(&(error, reason))?);
        let sealed = crypto::seal_bytes(&self.1, &context(source, account), &raw)
            .map_err(|_| anyhow::anyhow!("cannot encrypt account reasons"))?;
        sqlx::query("INSERT INTO legacy_account_reasons(account_id,envelope) VALUES(?,?)")
            .bind(account.to_string())
            .bind(sealed)
            .execute(&mut *db)
            .await?;
        let restored = read(db, &self.1, source, account)
            .await
            .map_err(|_| anyhow::anyhow!("cannot verify account reasons"))?;
        anyhow::ensure!(
            restored.0 == error && restored.1 == reason,
            "account reasons readback mismatch"
        );
        Ok(())
    }
}
