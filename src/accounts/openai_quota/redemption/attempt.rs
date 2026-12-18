use crate::accounts::{Error, Result};
use axum::http::StatusCode;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

pub(super) struct Attempt {
    account: String,
    workspace: Vec<u8>,
    holder: String,
    pub redeem_id: String,
    pub target: Option<Vec<u8>>,
}

impl Attempt {
    pub async fn claim(
        db: &mut SqliteConnection,
        account: &str,
        workspace: Vec<u8>,
        target: Option<Vec<u8>>,
    ) -> Result<Self> {
        let holder = Uuid::new_v4().to_string();
        let row:Option<(String,Option<Vec<u8>>)>=sqlx::query_as("INSERT INTO openai_quota_redemptions(account_id,workspace_tag,redeem_id,holder,lease_until,target_envelope)
            VALUES(?1,?2,?3,?4,unixepoch()+90,?5)
            ON CONFLICT(account_id,workspace_tag) DO UPDATE SET holder=excluded.holder,lease_until=excluded.lease_until
            WHERE openai_quota_redemptions.lease_until<=unixepoch() RETURNING redeem_id,target_envelope")
            .bind(account).bind(&workspace).bind(Uuid::new_v4().to_string()).bind(&holder).bind(target).fetch_optional(db).await?;
        let (redeem_id, target) = row.ok_or(Error::ProxyFailure(
            StatusCode::CONFLICT,
            "OPENAI_QUOTA_RESET_IN_PROGRESS",
            "quota reset already in progress",
        ))?;
        Ok(Self {
            account: account.into(),
            workspace,
            holder,
            redeem_id,
            target,
        })
    }

    pub async fn finish(&self, db: &SqlitePool, definitive: bool) -> Result<()> {
        let query = if definitive {
            "DELETE FROM openai_quota_redemptions WHERE account_id=? AND workspace_tag=? AND holder=?"
        } else {
            "UPDATE openai_quota_redemptions SET lease_until=0 WHERE account_id=? AND workspace_tag=? AND holder=?"
        };
        sqlx::query(query)
            .bind(&self.account)
            .bind(&self.workspace)
            .bind(&self.holder)
            .execute(db)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn claim(db: &SqlitePool, workspace: u8) -> Result<Attempt> {
        let mut conn = db.acquire().await?;
        Attempt::claim(
            &mut conn,
            "account",
            vec![workspace; 32],
            Some(Uuid::new_v4().as_bytes().to_vec()),
        )
        .await
    }

    #[tokio::test]
    async fn retry_reuses_redemption_and_stale_holder_cannot_finish_it() {
        let db = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql("CREATE TABLE upstream_account_data(account_id TEXT PRIMARY KEY); INSERT INTO upstream_account_data VALUES('account');")
            .execute(&db).await.unwrap();
        sqlx::raw_sql(include_str!(
            "../../../../migrations/0302_openai_quota_redemptions.sql"
        ))
        .execute(&db)
        .await
        .unwrap();
        sqlx::raw_sql(include_str!(
            "../../../../migrations/0459_reset_credit_target.sql"
        ))
        .execute(&db)
        .await
        .unwrap();
        let first = claim(&db, 1)
            .await
            .unwrap_or_else(|_| panic!("unexpected redemption storage failure"));
        assert!(matches!(
            claim(&db, 1).await,
            Err(Error::ProxyFailure(StatusCode::CONFLICT, _, _))
        ));
        let other = claim(&db, 2)
            .await
            .unwrap_or_else(|_| panic!("unexpected redemption storage failure"));
        assert_ne!(other.redeem_id, first.redeem_id);
        first
            .finish(&db, false)
            .await
            .unwrap_or_else(|_| panic!("unexpected redemption storage failure"));
        let retry = claim(&db, 1)
            .await
            .unwrap_or_else(|_| panic!("unexpected redemption storage failure"));
        assert_eq!(retry.redeem_id, first.redeem_id);
        assert_eq!(retry.target, first.target);
        sqlx::query("UPDATE openai_quota_redemptions SET lease_until=0 WHERE holder=?")
            .bind(&retry.holder)
            .execute(&db)
            .await
            .unwrap();
        let successor = claim(&db, 1)
            .await
            .unwrap_or_else(|_| panic!("unexpected redemption storage failure"));
        retry
            .finish(&db, true)
            .await
            .unwrap_or_else(|_| panic!("unexpected redemption storage failure"));
        retry
            .finish(&db, false)
            .await
            .unwrap_or_else(|_| panic!("unexpected redemption storage failure"));
        assert!(matches!(
            claim(&db, 1).await,
            Err(Error::ProxyFailure(StatusCode::CONFLICT, _, _))
        ));
        assert_eq!(successor.redeem_id, retry.redeem_id);
        successor
            .finish(&db, true)
            .await
            .unwrap_or_else(|_| panic!("unexpected redemption storage failure"));
        assert_ne!(
            claim(&db, 1)
                .await
                .unwrap_or_else(|_| panic!("unexpected redemption storage failure"))
                .redeem_id,
            successor.redeem_id
        );
    }
}
