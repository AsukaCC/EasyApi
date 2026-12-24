use super::*;
use serde_json::json;

#[test]
fn only_an_accepted_different_model_or_test_timeout_triggers() {
    let mut raw = json!({"model":"gpt-6.2-sol","status":"completed","result":{
        "decision":"reject","models":[{"model":"gpt-5.6-luna","probability":0.99}]
    }});
    assert_eq!(trigger(&raw), None);
    raw["result"]["decision"] = "accept".into();
    assert_eq!(trigger(&raw), None);
    for spelling in [
        "",
        "   ",
        "gpt-6.2-sol",
        "6.2-sol",
        "OpenAI/GPT_6.2_SOL",
        "gpt-6.2-sol-2026-12-01",
    ] {
        raw["result"]["accepted_model"] = spelling.into();
        assert_eq!(trigger(&raw), None, "{spelling}");
    }
    raw["result"]["accepted_model"] = "gpt-5.6-luna".into();
    assert_eq!(trigger(&raw), Some("mismatch"));
    raw["result"]["decision"] = "reject".into();
    assert_eq!(trigger(&raw), None);
    for reason in [
        "analysis_timeout",
        "analysis_failed",
        "insufficient_samples",
        "upstream_failed",
        "preparation_failed",
        "interrupted",
        "queue_expired",
        "billing_failed",
    ] {
        assert_eq!(trigger(&json!({"status":"failed","error":reason})), None);
    }
    for status in ["cancelled", "skipped", "queued", "waiting", "running"] {
        assert_eq!(trigger(&json!({"status":status,"error":"timeout"})), None);
    }
    assert_eq!(
        trigger(&json!({"status":"failed","error":"timeout"})),
        Some("timeout")
    );
}

const ID: &str = "cooled";
async fn setup() -> (tempfile::TempDir, Store, DateTime<Utc>) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("cooldown.sqlite"))
        .await
        .unwrap();
    let now = DateTime::from_timestamp_micros(super::super::now().timestamp_micros()).unwrap();
    let blob = crypto::seal_bytes(&store.1, ID, br#"{"credentials":{},"extra":{}}"#)
        .ok()
        .unwrap();
    sqlx::raw_sql("INSERT INTO users(id,email,password_hash,role) VALUES('owner','retest@example.test','','admin');
        INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('cooled','fixture','openai','apikey');")
        .execute(&store.0).await.unwrap();
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,status,schedulable)
        VALUES(?,?,randomblob(32),'fixture',0,1,1,10000,1,'active',1)")
        .bind(ID).bind(blob).execute(&store.0).await.unwrap();
    (dir, store, now)
}

async fn current(store: &Store, at: DateTime<Utc>) -> Account {
    let mut db = store.0.acquire().await.unwrap();
    Account::load(&mut db, store, ID, at).await.ok().unwrap()
}

async fn finish(store: &Store, at: DateTime<Utc>, result: Value) {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let account = Account::load(&mut tx, store, ID, at).await.ok().unwrap();
    let mut raw = account.current();
    if !super::super::state::pending(&raw) {
        raw = json!({"id":uuid::Uuid::new_v4(),"status":"running","user_id":"owner",
            "api_key_id":uuid::Uuid::new_v4(),"model":"gpt-6.2-sol","protocol":"chat",
            "reasoning_effort":"high","started_at":at-Duration::minutes(1),"sampling_mode":"independent"});
    }
    raw["finished_at"] = json!(at);
    if result.is_string() {
        raw["status"] = "failed".into();
        raw["error"] = result;
    } else {
        raw["status"] = "completed".into();
        raw["error"] = "".into();
        raw["result"] = result;
    }
    account
        .save(&mut tx, store, ID, &raw, true)
        .await
        .ok()
        .unwrap();
    tx.commit().await.unwrap();
}

async fn due(store: &Store) -> Option<i64> {
    sqlx::query_scalar(
        "SELECT fingerprint_cooldown_until_us FROM upstream_account_data WHERE account_id=?",
    )
    .bind(ID)
    .fetch_one(&store.0)
    .await
    .unwrap()
}

#[tokio::test]
async fn one_retest_after_restart_repeats_until_unattributed_and_keeps_the_manual_pause() {
    let (dir, store, at) = setup().await;
    finish(
        &store,
        at,
        json!({"decision":"accept","accepted_model":"gpt-5.6-luna"}),
    )
    .await;
    let first = at + Duration::hours(24);
    assert_eq!(due(&store).await, Some(first.timestamp_micros()));
    let old = current(&store, at).await;
    assert_eq!(old.reason(&store, ID, at), Some("fingerprint_cooldown"));
    scan(&store, first - Duration::microseconds(1))
        .await
        .ok()
        .unwrap();
    assert_eq!(current(&store, at).await.current()["status"], "completed");
    drop(store);
    let store = Store::open(&dir.path().join("cooldown.sqlite"))
        .await
        .unwrap();
    let (a, b) = tokio::join!(scan(&store, first), scan(&store, first));
    assert!(a.is_ok() && b.is_ok());
    let retry = current(&store, first).await;
    assert!(retry.cooling());
    assert_eq!(retry.reason(&store, ID, first), None);
    let snapshot = retry.current();
    assert_eq!(snapshot["status"], "queued");
    assert_eq!(snapshot["source"], "cooldown");
    assert_eq!(snapshot["operator_id"], "owner");
    assert_eq!(snapshot["user_id"], crate::system_tests::ID);
    assert_eq!(snapshot["system_test"], true);
    assert!(snapshot.get("api_key_id").is_none());
    for field in ["model", "protocol", "reasoning_effort"] {
        assert_eq!(snapshot[field], old.current()[field]);
    }
    scan(&store, first + Duration::seconds(5))
        .await
        .ok()
        .unwrap();
    assert_eq!(current(&store, first).await.current()["id"], snapshot["id"]);
    let ended = first + Duration::minutes(1);
    finish(&store, ended, json!("timeout")).await;
    let second = ended + Duration::hours(24);
    assert_eq!(due(&store).await, Some(second.timestamp_micros()));
    scan(&store, second).await.ok().unwrap();
    assert_ne!(
        current(&store, second).await.current()["id"],
        snapshot["id"]
    );
    sqlx::query("UPDATE upstream_account_data SET schedulable=0,overload_until=?")
        .bind(second.timestamp() + 60)
        .execute(&store.0)
        .await
        .unwrap();
    finish(
        &store,
        second,
        json!({"decision":"reject","models":[{"model":"gpt-5.6-luna"}]}),
    )
    .await;
    assert_eq!(due(&store).await, None);
    let flags: (bool,i64,bool) = sqlx::query_as("SELECT schedulable,overload_until,
        fingerprint_retest_options IS NULL AND fingerprint_retest_id IS NULL AND fingerprint_recheck_us IS NULL
        FROM upstream_account_data WHERE account_id=?").bind(ID).fetch_one(&store.0).await.unwrap();
    assert_eq!(flags, (false, second.timestamp() + 60, true));
    assert_eq!(
        current(&store, second).await.reason(&store, ID, second),
        Some("account_unavailable")
    );
}

#[tokio::test]
async fn match_or_unrelated_error_restores_and_revoked_owner_cannot_run() {
    let (_dir, store, mut at) = setup().await;
    for result in [
        json!({"decision":"accept","accepted_model":"gpt-6.2-sol"}),
        json!("insufficient_samples"),
    ] {
        finish(&store, at, json!("timeout")).await;
        at += Duration::hours(24);
        scan(&store, at).await.ok().unwrap();
        finish(&store, at, result).await;
        assert_eq!(due(&store).await, None);
        assert_eq!(current(&store, at).await.reason(&store, ID, at), None);
    }
    finish(&store, at, json!("timeout")).await;
    sqlx::query("UPDATE users SET role='user' WHERE id='owner'")
        .execute(&store.0)
        .await
        .unwrap();
    at += Duration::hours(24);
    scan(&store, at).await.ok().unwrap();
    assert_eq!(due(&store).await, None);
    let latest = current(&store, at).await.current();
    assert_eq!(latest["status"], "failed");
    assert_eq!(latest["error"], "preparation_failed");
}

#[tokio::test]
async fn the_ordinary_schedule_skips_cooldown_slots_instead_of_testing_twice() {
    use crate::accounts::fingerprint::schedule;
    let (_dir, store, at) = setup().await;
    let options = crypto::seal_bytes(
        &store.1,
        "model-fingerprint-schedule/fixture",
        br#"{"model_id":"other","api_key_id":"missing","protocol":"chat","tests_per_day":4}"#,
    )
    .ok()
    .unwrap();
    sqlx::query(
        "INSERT INTO model_fingerprint_schedules(id,account_id,user_id,enabled,options,next_run_us)
        VALUES('fixture',?,'owner',1,?,0)",
    )
    .bind(ID)
    .bind(options)
    .execute(&store.0)
    .await
    .unwrap();
    finish(&store, at, json!("timeout")).await;
    schedule::due::scan(&store).await.ok().unwrap();
    assert_eq!(current(&store, at).await.current()["error"], "timeout");
    let due_at = at + Duration::hours(24);
    scan(&store, due_at).await.ok().unwrap();
    let retest = current(&store, due_at).await.current();
    assert_eq!(retest["source"], "cooldown");
    assert_eq!(retest["model"], "gpt-6.2-sol");
    finish(&store, due_at, json!({"decision":"reject"})).await;
    let next: i64 = sqlx::query_scalar(
        "SELECT next_run_us FROM model_fingerprint_schedules WHERE account_id=? AND enabled",
    )
    .bind(ID)
    .fetch_one(&store.0)
    .await
    .unwrap();
    assert!(next > due_at.timestamp_micros());
    assert!(due(&store).await.is_none());
}

#[tokio::test]
async fn concurrent_test_receipts_apply_the_upstream_quota_once_without_a_wallet() {
    use crate::{
        system_tests::{Outcome, Purpose, Request, Usage},
        wallet::Amount,
    };
    let (_dir, store, _at) = setup().await;
    let blob = crypto::seal_bytes(
        &store.1,
        ID,
        br#"{"credentials":{},"extra":{"quota_limit":100}}"#,
    )
    .ok()
    .unwrap();
    sqlx::query("UPDATE upstream_account_data SET rate_units=15000,envelope=? WHERE account_id=?")
        .bind(blob)
        .bind(ID)
        .execute(&store.0)
        .await
        .unwrap();
    let ticket = Request::new(Purpose::Fingerprint)
        .for_account(ID)
        .start(&store)
        .await
        .unwrap();
    let record = async || {
        ticket
            .record(
                &store,
                Outcome::Success,
                std::time::Duration::from_millis(10),
                Usage {
                    input: 5,
                    output: 1,
                    base: Amount::from_units(200_000_000).unwrap(),
                    meter_account: true,
                    ..Default::default()
                },
            )
            .await
    };
    let (a, b) = tokio::join!(record(), record());
    a.unwrap();
    b.unwrap();
    let saved: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(ID)
            .fetch_one(&store.0)
            .await
            .unwrap();
    let fields = crypto::open(&store.1, ID, &saved).ok().unwrap();
    assert_eq!(
        fields.extra.unwrap()["quota_used"]
            .to_string()
            .trim_matches('"'),
        "3.00000000"
    );
    for sql in [
        "SELECT count(*) FROM wallet_usage_debits",
        "SELECT count(*) FROM message_calls",
        "SELECT count(*) FROM personal_keys",
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&store.0)
                .await
                .unwrap(),
            0
        );
    }
}
