use super::{manifest_request, next_scheduled, oauth::Rejection};
use crate::{
    Store,
    accounts::{crypto, dto::PrivateFields},
};
use serde_json::{Value, json};

const GROUP: &str = "00000000-0000-7000-8000-000000000001";

async fn account(store: &Store, id: &str, parent: Option<&str>, credentials: Value) {
    sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,parent_account_id,quota_dimension)
        VALUES(?1,?1,'openai','oauth',?2,CASE WHEN ?2 IS NULL THEN 'global' ELSE 'spark' END)")
        .bind(id).bind(parent).execute(&store.0).await.unwrap();
    let fields = PrivateFields {
        credentials: credentials.as_object().unwrap().clone(),
        error_message: String::new(),
        temp_unschedulable_reason: String::new(),
        notes: None,
        extra: None,
    };
    let sealed = crypto::seal(&store.1, id, &fields).ok().unwrap();
    sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause)
        VALUES(?1,?2,randomblob(32),?1,0,1,1,10000,1)")
        .bind(id).bind(sealed).execute(&store.0).await.unwrap();
}

#[tokio::test]
async fn shadow_manifest_rejections_follow_credential_owner_and_ignore_rotated_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("accounts.sqlite"))
        .await
        .unwrap();
    account(
        &store,
        "parent",
        None,
        json!({"access_token":"synthetic","refresh_token":"synthetic-refresh"}),
    )
    .await;
    account(&store, "shadow", Some("parent"), json!({})).await;
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) VALUES('shadow',?)")
        .bind(GROUP)
        .execute(&store.0)
        .await
        .unwrap();
    sqlx::query("UPDATE upstream_account_data SET schedulable=0,rate_limit_reset_at=unixepoch()+3600 WHERE account_id='parent'")
        .execute(&store.0).await.unwrap();
    let mut tx = store.0.begin().await.unwrap();
    let selected = next_scheduled(&mut tx, &store.1, GROUP, &Default::default())
        .await
        .ok()
        .unwrap()
        .unwrap();
    assert_eq!(selected.id, "shadow");
    let request = manifest_request(&mut tx, &store, &selected.id, "")
        .await
        .ok()
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    let owner = request.owner.unwrap();
    assert_eq!(owner.id, "parent");
    owner.reject(&store, Rejection::Expired).await.ok().unwrap();
    let (cooling,shadow_healthy):(bool,bool)=sqlx::query_as(
        "SELECT p.temp_unschedulable_until>unixepoch(), s.schedulable AND s.status='active' AND s.temp_unschedulable_until IS NULL
         FROM upstream_account_data p, upstream_account_data s WHERE p.account_id='parent' AND s.account_id='shadow'"
    ).fetch_one(&store.0).await.unwrap();
    assert!(cooling && shadow_healthy);
    let mut tx = store.0.begin().await.unwrap();
    assert!(
        next_scheduled(&mut tx, &store.1, GROUP, &Default::default())
            .await
            .ok()
            .unwrap()
            .is_none()
    );
    tx.commit().await.unwrap();

    sqlx::query("UPDATE upstream_account_data SET credential_tag=randomblob(32), temp_unschedulable_until=NULL WHERE account_id='parent'")
        .execute(&store.0).await.unwrap();
    owner.reject(&store, Rejection::Revoked).await.ok().unwrap();
    let status: String =
        sqlx::query_scalar("SELECT status FROM upstream_account_data WHERE account_id='parent'")
            .fetch_one(&store.0)
            .await
            .unwrap();
    assert_eq!(status, "active");
    let mut tx = store.0.begin().await.unwrap();
    let fresh = manifest_request(&mut tx, &store, "shadow", "")
        .await
        .ok()
        .unwrap()
        .unwrap()
        .owner
        .unwrap();
    tx.commit().await.unwrap();
    fresh.reject(&store, Rejection::Revoked).await.ok().unwrap();
    let (parent, shadow):(String,String)=sqlx::query_as("SELECT p.status,s.status FROM upstream_account_data p, upstream_account_data s WHERE p.account_id='parent' AND s.account_id='shadow'")
        .fetch_one(&store.0).await.unwrap();
    assert_eq!((parent.as_str(), shadow.as_str()), ("error", "active"));
}

#[tokio::test]
async fn oauth_transport_reads_live_results_and_disables_at_only_account_on_401() {
    // Only the test process can replace the fixed TLS URL and allow the loopback listener.
    const CHILD: &str = "EASYAPI_MANIFEST_OAUTH_FIXTURE";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                concat!(
                    module_path!(),
                    "::oauth_transport_reads_live_results_and_disables_at_only_account_on_401"
                )
                .strip_prefix("easyapi::")
                .unwrap(),
            ])
            .env(CHILD, "1")
            .env("SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS", "true")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"));
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("accounts.sqlite"))
        .await
        .unwrap();
    account(&store, "one", None, json!({"access_token":"synthetic"})).await;
    let mut tx = store.0.begin().await.unwrap();
    let mut request = manifest_request(&mut tx, &store, "one", "0.1.0")
        .await
        .ok()
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = calls.clone();
    let app = axum::Router::new().route(
        "/models",
        axum::routing::get(move |headers: axum::http::HeaderMap| {
            let count = count.clone();
            async move {
                assert_eq!(headers["authorization"], "Bearer synthetic");
                assert!(headers.get("if-none-match").is_none());
                match count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
                    0 => (
                        axum::http::StatusCode::OK,
                        r#"{"models":[{"slug":"first"}]}"#,
                    ),
                    1 => (
                        axum::http::StatusCode::OK,
                        r#"{"models":[{"slug":"second"}]}"#,
                    ),
                    _ => (
                        axum::http::StatusCode::UNAUTHORIZED,
                        r#"{"detail":"expired"}"#,
                    ),
                }
            }
        }),
    );
    let mock = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    request.url = format!("http://{addr}/models").parse().unwrap();
    for slug in ["first", "second"] {
        let body = request.oauth_body(&store).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["models"][0]["slug"],
            slug
        );
    }
    let error = request.oauth_body(&store).await.unwrap_err();
    assert!(error.retryable());
    let (status, schedulable): (String, bool) = sqlx::query_as(
        "SELECT status,schedulable FROM upstream_account_data WHERE account_id='one'",
    )
    .fetch_one(&store.0)
    .await
    .unwrap();
    assert_eq!(status, "error");
    assert!(!schedulable);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 3);
    mock.abort();
}
