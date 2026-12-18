use easyapi::{
    Store,
    wallet::{Amount, DebitOutcome, UsageDebit, apply_usage_debit},
};
use sqlx::{SqlitePool, sqlite::SqliteConnectOptions};
use std::{path::Path, process::Command};

const ZERO: &str = "0.00000000";

#[tokio::test]
#[cfg(feature = "legacy-postgres")]
async fn paid_order_grants_once_and_the_second_order_waits_for_the_platform() {
    let (dir, db) = fixture().await;
    let store = Store::open(&dir.path().join("wallet.sqlite"))
        .await
        .unwrap();
    let user = uuid::Uuid::now_v7().to_string();
    let group = uuid::Uuid::now_v7().to_string();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query(
        "INSERT INTO users(id,email,password_hash,role) VALUES(?,'p@example.test','unused','user')",
    )
    .bind(&user)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE wallet_balances SET recharge_balance='3.00000000' WHERE user_id=?")
        .bind(&user)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO groups(id,name,platform,subscription_type) VALUES(?,'Plan group','openai','subscription')",
    )
    .bind(&group)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO managed_payment_plans(id,group_id,name,price,created_us,updated_us) VALUES('p',?,'plan','1.00',1,1)").bind(&group).execute(&mut *tx).await.unwrap();
    for expected in ["active", "pending"] {
        let order = uuid::Uuid::now_v7().to_string();
        let row = serde_json::json!({"id":order,"user_id":user,"plan_id":"p","status":"PAID","out_trade_no":order,
            "order_type":"subscription","payment_type":"wallet","subscription_group_id":group,"subscription_days":7,
            "subscription_reset_card_count":2,"subscription_reset_card_validity_days":14});
        store
            .import_payment_history_record(&mut tx, "order", &row, 1, None)
            .await
            .unwrap();
        easyapi::wallet::reserve_subscription_order(&mut tx, &user, &order, &order, "p")
            .await
            .unwrap();
        for _ in 0..2 {
            let receipt = store
                .fulfill_subscription_entitlement(&mut tx, &order, chrono_tz::UTC)
                .await
                .unwrap();
            assert_eq!(receipt["activation_status"], expected);
        }
        let n:i64=sqlx::query_scalar("SELECT count(*) FROM subscription_reset_cards WHERE source_type='payment_order' AND source_id=?").bind(&order).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(n, if expected == "active" { 2 } else { 0 });
        let audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM payment_history_records WHERE kind='audit' AND parent=?",
        )
        .bind(order)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(audits, 1);
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn capture_and_release_settle_the_original_allocations_and_stock_once() {
    use easyapi::wallet::{HoldSettlement, reserve_subscription_order, settle_subscription_hold};
    for action in [HoldSettlement::Capture, HoldSettlement::Release] {
        let (_dir, db) = fixture().await;
        sqlx::raw_sql("INSERT INTO managed_payment_plans(id,group_id,name,price,stock_quantity,created_us,updated_us) VALUES('p','g','Plan','1.25',2,0,0);
            INSERT INTO payment_history_records VALUES('order','o','u',1,NULL,'PAID','subscription','wallet','','','trade',X'00');").execute(&db).await.unwrap();
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let hold = reserve_subscription_order(&mut tx, "u", "o", "trade", "p")
            .await
            .unwrap();
        sqlx::query("CREATE TRIGGER fail_close BEFORE INSERT ON subscription_hold_settlements BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&mut *tx).await.unwrap();
        assert!(
            settle_subscription_hold(&mut tx, "o", &hold, action)
                .await
                .is_err()
        );
        let before:(String,i64,i64)=sqlx::query_as("SELECT frozen_bonus_balance,stock_quantity,stock_frozen FROM wallet_balances CROSS JOIN admin_payment_plan_catalog WHERE user_id='u' AND id='p'").fetch_one(&mut *tx).await.unwrap();
        assert_eq!(before, ("1.10000000".into(), 2, 1));
        sqlx::query("DROP TRIGGER fail_close")
            .execute(&mut *tx)
            .await
            .unwrap();
        for _ in 0..2 {
            settle_subscription_hold(&mut tx, "o", &hold, action)
                .await
                .unwrap();
        }
        let capture = matches!(action, HoldSettlement::Capture);
        let opposite = if capture {
            HoldSettlement::Release
        } else {
            HoldSettlement::Capture
        };
        assert!(
            settle_subscription_hold(&mut tx, "o", &hold, opposite)
                .await
                .is_err()
        );
        tx.commit().await.unwrap();
        let (r,b,fr,fb,q,f):(String,String,String,String,i64,i64)=sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance,stock_quantity,stock_frozen FROM wallet_balances CROSS JOIN admin_payment_plan_catalog WHERE user_id='u' AND id='p'").fetch_one(&db).await.unwrap();
        assert_eq!(
            (r.as_str(), b.as_str()),
            if capture {
                ("0.25000000", ZERO)
            } else {
                ("0.50000000", "1.00000000")
            }
        );
        assert_eq!(
            (fr.as_str(), fb.as_str(), q, f),
            (ZERO, "0.10000000", if capture { 1 } else { 2 }, 0)
        );
        let (remaining,spent,frozen):(String,String,String)=sqlx::query_as("SELECT remaining_amount,spent_amount,frozen_amount FROM wallet_bonus_grants WHERE id='a'").fetch_one(&db).await.unwrap();
        assert_eq!(frozen, "0.10000000");
        assert_eq!(
            (remaining.as_str(), spent.as_str()),
            if capture {
                (ZERO, "0.20000000")
            } else {
                ("0.20000000", ZERO)
            }
        );
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM subscription_hold_point_events WHERE source_id='o'",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(count, 2);
    }
}

#[tokio::test]
async fn concurrent_subscription_holds_share_the_last_inventory_unit() {
    let (_dir, db) = fixture().await;
    sqlx::raw_sql("INSERT INTO managed_payment_plans(id,group_id,name,price,stock_quantity,created_us,updated_us) VALUES('p','g','Last','0.25',1,1,1);
        INSERT INTO payment_history_records VALUES('order','one','u',1,NULL,'PAID','subscription','wallet','','','one',X'00'),('order','two','u',1,NULL,'PAID','subscription','wallet','','','two',X'00');").execute(&db).await.unwrap();
    let reserve = |id: &'static str| {
        let db = db.clone();
        async move {
            let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
            let result =
                easyapi::wallet::reserve_subscription_order(&mut tx, "u", id, id, "p").await;
            tx.commit().await.unwrap();
            result
        }
    };
    let (a, b) = tokio::join!(reserve("one"), reserve("two"));
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(
        a.err().or(b.err()).unwrap().to_string(),
        "subscription plan is sold out"
    );
    let totals:(i64,i64,String)=sqlx::query_as("SELECT (SELECT count(*) FROM subscription_order_holds),(SELECT count(*) FROM subscription_hold_ledger),bonus_balance FROM wallet_balances WHERE user_id='u'").fetch_one(&db).await.unwrap();
    assert_eq!(totals, (1, 1, "0.75000000".into()));
}

#[tokio::test]
async fn subscription_reservation_freezes_fifo_and_replays_by_order() {
    use easyapi::wallet::reserve_subscription_order;
    let (_dir, db) = fixture().await;
    sqlx::raw_sql("INSERT INTO managed_payment_plans(id,group_id,name,price,stock_quantity,created_us,updated_us)
      VALUES('p','g','plan','1.25',1,0,0);
      INSERT INTO payment_history_records VALUES('order','o','u',1,NULL,'PAID','subscription','wallet','','','trade',X'00');
      CREATE TRIGGER fail_late BEFORE UPDATE ON wallet_balances BEGIN SELECT RAISE(ABORT,'fixture'); END;").execute(&db).await.unwrap();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    assert!(
        reserve_subscription_order(&mut tx, "u", "o", "trade", "p")
            .await
            .is_err()
    );
    tx.commit().await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM subscription_order_holds")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    sqlx::query("DROP TRIGGER fail_late")
        .execute(&db)
        .await
        .unwrap();
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let hold = reserve_subscription_order(&mut tx, "u", "o", "trade", "p")
        .await
        .unwrap();
    assert_eq!(
        hold,
        reserve_subscription_order(&mut tx, "u", "o", "trade", "p")
            .await
            .unwrap()
    );
    assert!(
        reserve_subscription_order(&mut tx, "u", "o", "other-trade", "p")
            .await
            .is_err()
    );
    tx.commit().await.unwrap();
    let buckets:(String,String,String,String)=sqlx::query_as("SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id='u'").fetch_one(&db).await.unwrap();
    assert_eq!(
        buckets,
        (
            "0.25000000".into(),
            ZERO.into(),
            "0.25000000".into(),
            "1.10000000".into()
        )
    );
    let (allocations,frozen):(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM subscription_hold_allocations),stock_frozen FROM admin_payment_plan_catalog WHERE id='p'").fetch_one(&db).await.unwrap();
    assert_eq!((allocations, frozen), (3, 1));
}

async fn connect(path: &Path) -> SqlitePool {
    SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(path)
            .foreign_keys(true),
    )
    .await
    .unwrap()
}
async fn fixture() -> (tempfile::TempDir, SqlitePool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wallet.sqlite");
    drop(Store::open(&path).await.unwrap());
    let db = connect(&path).await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user'),('other','other@example.test','unused','user');
        INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at) VALUES('k','u','fixture',zeroblob(32),zeroblob(48),'{}','fixture','fixture');
        UPDATE wallet_balances SET recharge_balance='0.50000000',bonus_balance='1.00000000',frozen_bonus_balance='0.10000000',total_recharged='9.00000000' WHERE user_id='u';
        INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,frozen_amount,created_at_us,updated_at_us,expires_at_us,source_type,status) VALUES
        ('c','u','0.50000000','0.50000000','0.00000000',2,2,NULL,'fixture','active'),
        ('a','u','0.30000000','0.20000000','0.10000000',1,1,0,'fixture','held'),
        ('b','u','0.30000000','0.30000000','0.00000000',1,1,0,'fixture','active'),
        ('z','other','9.00000000','9.00000000','0.00000000',0,0,NULL,'fixture','active');").execute(&db).await.unwrap();
    (dir, db)
}

fn debit(tag: u8, cost: &str) -> UsageDebit<'static> {
    UsageDebit {
        user_id: "u",
        key_id: "k",
        request_tag: [tag; 32],
        fingerprint: [tag; 32],
        cost: Amount::parse(cost).unwrap(),
    }
}
async fn run(db: &SqlitePool, d: &UsageDebit<'_>) -> anyhow::Result<DebitOutcome> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let result = apply_usage_debit(&mut tx, d).await;
    // Deliberately commit even on error to exercise the helper's savepoint.
    tx.commit().await?;
    result
}
async fn summary(db: &SqlitePool) -> (String, String, i64) {
    sqlx::query_as("SELECT recharge_balance,bonus_balance,(SELECT count(*) FROM wallet_usage_debits) FROM wallet_balances WHERE user_id='u'").fetch_one(db).await.unwrap()
}
async fn grants(db: &SqlitePool) -> Vec<(String, String, String, String)> {
    sqlx::query_as(
        "SELECT id,remaining_amount,spent_amount,status FROM wallet_bonus_grants ORDER BY id",
    )
    .fetch_all(db)
    .await
    .unwrap()
}

#[tokio::test]
async fn fifo_spend_uses_only_funded_grants_preserving_frozen_and_recharge_totals() {
    let (_dir, db) = fixture().await;
    assert_eq!(
        run(&db, &debit(1, "0.25000000")).await.unwrap(),
        DebitOutcome::Applied
    );
    let rows = grants(&db).await;
    assert_eq!(
        rows[0],
        ("a".into(), ZERO.into(), "0.20000000".into(), "held".into())
    );
    assert_eq!(
        rows[1],
        (
            "b".into(),
            "0.25000000".into(),
            "0.05000000".into(),
            "active".into()
        )
    );
    assert_eq!(rows[3].1, "9.00000000");
    // Soft deletion after a successful upstream response cannot waive the charge.
    sqlx::query(
        "UPDATE personal_keys SET deleted_at='revoked',envelope=NULL,lookup=NULL WHERE id='k'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert_eq!(
        run(&db, &debit(2, "1.25000001")).await.unwrap(),
        DebitOutcome::Applied
    );
    assert_eq!(summary(&db).await, ("-0.00000001".into(), ZERO.into(), 2));
    let rec:(String,String,String,String,String,String,String) = sqlx::query_as("SELECT amount,bonus_amount,recharge_amount,recharge_before,recharge_after,bonus_before,bonus_after FROM wallet_usage_debits WHERE request_tag=?").bind(&[2u8;32][..]).fetch_one(&db).await.unwrap();
    assert_eq!(
        rec,
        (
            "-1.25000001".into(),
            "-0.75000000".into(),
            "-0.50000001".into(),
            "0.50000000".into(),
            "-0.00000001".into(),
            "0.75000000".into(),
            ZERO.into()
        )
    );
    let fixed:(String,String,String)=sqlx::query_as("SELECT frozen_recharge_balance,frozen_bonus_balance,total_recharged FROM wallet_balances WHERE user_id='u'").fetch_one(&db).await.unwrap();
    assert_eq!(
        fixed,
        (ZERO.into(), "0.10000000".into(), "9.00000000".into())
    );
    assert_eq!(grants(&db).await[1].3, "spent");
}

#[tokio::test]
async fn identical_requests_charge_once_distinct_keys_and_requests_charge_independently() {
    let (_dir, db) = fixture().await;
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let db = db.clone();
        tasks.spawn(async move { run(&db, &debit(1, "0.10000000")).await.unwrap() });
    }
    let mut applied = 0;
    while let Some(r) = tasks.join_next().await {
        applied += usize::from(r.unwrap() == DebitOutcome::Applied);
    }
    assert_eq!(applied, 1);
    let mut diff = debit(1, "0.10000000");
    diff.fingerprint = [8; 32];
    assert!(run(&db, &diff).await.is_err());
    assert!(run(&db, &debit(1, "0.20000000")).await.is_err());
    assert_eq!(
        summary(&db).await,
        ("0.50000000".into(), "0.90000000".into(), 1)
    );
    sqlx::query("INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k2','u','fixture','{}','then','then','then')").execute(&db).await.unwrap();
    let other = UsageDebit {
        key_id: "k2",
        ..debit(1, "0.10000000")
    };
    let next = debit(2, "0.10000000");
    let (a, b) = tokio::join!(run(&db, &other), run(&db, &next));
    assert_eq!(
        (a.unwrap(), b.unwrap()),
        (DebitOutcome::Applied, DebitOutcome::Applied)
    );
    assert_eq!(
        summary(&db).await,
        ("0.50000000".into(), "0.70000000".into(), 3)
    );
}

#[tokio::test]
async fn errors_roll_back_all_partial_effects_even_if_caller_commits() {
    let (_dir, db) = fixture().await;
    let initial = summary(&db).await;
    let initial_grants = grants(&db).await;
    let d = debit(1, "0.74000000");
    let other = UsageDebit {
        user_id: "other",
        ..debit(2, "0.25000000")
    };
    assert!(run(&db, &other).await.is_err());
    assert!(run(&db, &debit(2, ZERO)).await.is_err());
    sqlx::query("UPDATE installation SET native_dispatch=0")
        .execute(&db)
        .await
        .unwrap();
    assert!(run(&db, &d).await.is_err());
    sqlx::raw_sql("UPDATE installation SET native_dispatch=1; CREATE TRIGGER reject_entry BEFORE INSERT ON wallet_usage_debits BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").execute(&db).await.unwrap();
    assert!(run(&db, &d).await.is_err());
    assert_eq!(summary(&db).await, initial);
    assert_eq!(grants(&db).await, initial_grants);
    sqlx::query("DROP TRIGGER reject_entry")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(run(&db, &d).await.unwrap(), DebitOutcome::Applied);
}

#[tokio::test]
async fn grant_scan_crosses_a_batch_and_does_not_spend_an_unfunded_bonus_bucket() {
    let (_dir, db) = fixture().await;
    sqlx::raw_sql("DELETE FROM wallet_bonus_grants WHERE user_id='u';
        WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<65)
        INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,status,source_type,created_at_us,updated_at_us)
        SELECT printf('g%02d',i),'u','0.01000000','0.01000000','active','fixture',1,1 FROM n;").execute(&db).await.unwrap();
    run(&db, &debit(1, "0.65000001")).await.unwrap();
    assert_eq!(
        summary(&db).await,
        ("0.49999999".into(), "0.35000000".into(), 1)
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM wallet_bonus_grants WHERE user_id='u' AND spent_amount='0.01000000' AND status='spent'").fetch_one(&db).await.unwrap();
    assert_eq!(n, 65);
}

#[tokio::test]
async fn recharge_overflow_after_bonus_consumption_leaves_no_debit() {
    let (_dir, db) = fixture().await;
    sqlx::query(
        "UPDATE wallet_balances SET recharge_balance='-999999999999.99999999' WHERE user_id='u'",
    )
    .execute(&db)
    .await
    .unwrap();
    let initial = grants(&db).await;
    assert!(run(&db, &debit(1, "1.00000001")).await.is_err());
    assert_eq!(
        summary(&db).await,
        ("-999999999999.99999999".into(), "1.00000000".into(), 0)
    );
    assert_eq!(grants(&db).await, initial);
}

#[tokio::test]
async fn process_exit_on_either_side_of_commit_recovers_the_correct_receipt() {
    const PHASE: &str = "EASYAPI_TEST_WALLET_EXIT_PHASE";
    const DATABASE: &str = "EASYAPI_TEST_WALLET_CRASH_DB";
    let d = debit(1, "0.25000000");
    if let (Ok(phase), Some(path)) = (std::env::var(PHASE), std::env::var_os(DATABASE)) {
        let db = connect(Path::new(&path)).await;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
        assert_eq!(
            apply_usage_debit(&mut tx, &d).await.unwrap(),
            DebitOutcome::Applied
        );
        if phase == "after" {
            tx.commit().await.unwrap();
        }
        std::process::exit(37); // no destructors; OS closes the real WAL connection
    }
    let (dir, db) = fixture().await;
    db.close().await;
    for phase in ["before", "after"] {
        let path = dir.path().join("wallet.sqlite");
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "process_exit_on_either_side_of_commit_recovers_the_correct_receipt",
            ])
            .env(PHASE, phase)
            .env(DATABASE, &path)
            .status()
            .unwrap();
        assert_eq!(child.code(), Some(37));
        let reopened = connect(&path).await;
        if phase == "before" {
            assert_eq!(
                summary(&reopened).await,
                ("0.50000000".into(), "1.00000000".into(), 0)
            );
            assert_eq!(grants(&reopened).await[0].1, "0.20000000");
        } else {
            assert_eq!(
                run(&reopened, &d).await.unwrap(),
                DebitOutcome::AlreadyApplied
            );
            assert_eq!(
                summary(&reopened).await,
                ("0.50000000".into(), "0.75000000".into(), 1)
            );
        }
        reopened.close().await;
    }
}

#[tokio::test]
async fn migrated_wallet_checks_source_and_preserves_frozen_funds_on_repeat_debit() {
    let (_dir, db) = fixture().await;
    sqlx::raw_sql("UPDATE installation SET native_dispatch=0;
        INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'source',0,'0','0','0');
        INSERT INTO legacy_usage_billing_manifest VALUES(1,'source',0,0,0);
        INSERT INTO legacy_wallet_history_manifest VALUES(1,'source',1,'0.00000000');
        INSERT INTO legacy_point_manifest VALUES(1,'source',1,0,'0.00000000','0.00000000');
        INSERT INTO legacy_grant_manifest VALUES(1,'source',3,1,0,0);
        INSERT INTO legacy_hold_manifest VALUES(1,'source',1,1,0,0,0,0);
        INSERT INTO legacy_grant_openings VALUES('u',3,'1.00000000','0.10000000','1.00000000','0.10000000',1);")
        .execute(&db).await.unwrap();
    let d = debit(1, "1.25000000");
    let initial = summary(&db).await;
    assert!(run(&db, &d).await.is_err());
    sqlx::raw_sql(
        "INSERT INTO legacy_hold_openings VALUES('u','0.10000000','0.00000000','0.00000000','0.00000000',0);
        UPDATE legacy_point_manifest SET source_id='different'",
    )
    .execute(&db)
    .await
    .unwrap();
    assert!(run(&db, &d).await.is_err());
    assert_eq!(summary(&db).await, initial);
    sqlx::query("UPDATE legacy_point_manifest SET source_id='source'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(run(&db, &d).await.unwrap(), DebitOutcome::Applied);
    assert_eq!(run(&db, &d).await.unwrap(), DebitOutcome::AlreadyApplied);
    assert_eq!(summary(&db).await, ("0.25000000".into(), ZERO.into(), 1));
}
