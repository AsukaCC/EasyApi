use easyapi::{SignupInvitationError, Store};
use sqlx::{Sqlite, SqlitePool, Transaction};

async fn new_user(pool: &SqlitePool, id: &str) -> Transaction<'static, Sqlite> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query("INSERT INTO users(id,email,password_hash,role) VALUES(?,?,'fixture','user')")
        .bind(id)
        .bind(format!("{id}@example.test"))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

#[tokio::test]
async fn required_and_optional_signup_share_rewards_but_have_distinct_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signup.sqlite");
    let _store = Store::open(&path).await.unwrap();
    let pool = SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&path))
        .await
        .unwrap();
    let mut inviter = new_user(&pool, "owner").await;
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&mut *inviter)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_affiliates(user_id,aff_code,created_us,updated_us) VALUES('owner','SOURCE',1,1)").execute(&mut *inviter).await.unwrap();
    sqlx::query("UPDATE wallet_recharge_policy SET affiliate_enabled=1")
        .execute(&mut *inviter)
        .await
        .unwrap();
    sqlx::query("INSERT OR REPLACE INTO registration_settings VALUES('invitation_code_enabled','true'),('affiliate_user_visible','true')").execute(&mut *inviter).await.unwrap();
    sqlx::query("INSERT INTO affiliate_reward_settings VALUES('affiliate_inviter_binding_reward_points','2'),('affiliate_invitee_binding_reward_points','3')").execute(&mut *inviter).await.unwrap();
    inviter.commit().await.unwrap();
    for (user, code, legacy, expected) in [
        ("missing", "", "", SignupInvitationError::Required),
        ("bad", "NOPE", "SOURCE", SignupInvitationError::Invalid),
    ] {
        let tx = new_user(&pool, user).await;
        assert_eq!(
            Store::commit_signup_invitation(tx, user, code, legacy).await,
            Err(expected)
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM users WHERE id=?")
                .bind(user)
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
    Store::commit_signup_invitation(new_user(&pool, "joined").await, "joined", "  ", " source ")
        .await
        .unwrap();
    sqlx::query(
        "UPDATE registration_settings SET value='false' WHERE name='invitation_code_enabled'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("CREATE TRIGGER reject_grant BEFORE INSERT ON affiliate_wallet_credits WHEN NEW.user_id='optional' BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&pool).await.unwrap();
    Store::commit_signup_invitation(new_user(&pool, "optional").await, "optional", "SOURCE", "")
        .await
        .unwrap();
    let stored:(Option<String>,i64,i64)=sqlx::query_as("SELECT inviter_id,(SELECT aff_count FROM user_affiliates WHERE user_id='owner'),(SELECT count(*) FROM affiliate_wallet_credits) FROM user_affiliates WHERE user_id='optional'").fetch_one(&pool).await.unwrap();
    assert_eq!(stored, (None, 1, 2));
}
