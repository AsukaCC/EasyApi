use super::*;
use crate::accounts::{dto::PrivateFields, openai_health};
use serde_json::json;

const MODEL: &str = "gpt-5.3-codex-spark";
const GROUP: &str = "shadow-group";

async fn fixture(parent_credentials: Value) -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("state")).await.unwrap();
    let mut tx = store.0.begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('parent','P','openai','oauth');
         INSERT INTO upstream_accounts(id,name,platform,account_type,parent_account_id,quota_dimension)
             VALUES('child','C','openai','oauth','parent','spark');
         INSERT INTO groups(id,name,platform) VALUES('shadow-group','shadow fixture','openai');
         INSERT INTO upstream_account_groups(account_id,group_id) VALUES('child','shadow-group');"
    ).execute(&mut *tx).await.unwrap();
    let child_credentials = json!({
        "model_mapping":{(MODEL):MODEL},
        "temp_unschedulable_enabled":true,
        "temp_unschedulable_rules":[{"error_code":401,"scope":"model","keywords":["revoked"],"duration_minutes":10}]
    });
    for (id, credentials) in [("parent", parent_credentials), ("child", child_credentials)] {
        let private: PrivateFields = serde_json::from_value(json!({
            "credentials":credentials, "extra":{"openai_long_context_billing_enabled":id=="parent", "openai_oauth_responses_websockets_v2_enabled":id=="child"}
        }))
        .unwrap();
        sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause)
            VALUES(?1,?2,randomblob(32),?1,0,2,1,10000,1)")
            .bind(id).bind(crypto::seal(&store.1,id,&private).ok().unwrap()).execute(&mut *tx).await.unwrap();
    }
    sqlx::query("UPDATE upstream_account_data SET schedulable=0,rate_limit_reset_at=unixepoch()+3600,overload_until=unixepoch()+120 WHERE account_id='parent'")
        .execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    (dir, store)
}

async fn route(store: &Store, model: &str) -> Option<Account> {
    route_for(store, model, Transport::Http(None, &[])).await
}

async fn route_for(store: &Store, model: &str, transport: Transport<'_>) -> Option<Account> {
    let mut tx = store.0.begin().await.unwrap();
    let target = Target {
        oauth_only: false,
        require_privacy: false,
        image: None,
        standalone: None,
        profit_gate: None,
        count_tokens: false,
        platform: "openai",
        chat: false,
        responses_bridge: false,
        messages_ingress: matches!(transport, Transport::Http(..)),
        scheduling: None,
        held_slot: None,
        session_preference: None,
        connected_account: None,
        model,
        owner_alias: None,
        http_selection_model: None,
        messages_default_model: None,
        channel_billing_model: None,
        require_forwarding: false,
        use_result_price: false,
        channel: &Default::default(),
        priced_model: None,
        group_forwarded: false,
        compact: false,
    };
    let (account, _) = select(
        &mut tx,
        store,
        &crate::accounts::scheduling_pool::Pool::group(Some(GROUP)),
        target,
        transport,
        &Default::default(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    account
}

async fn rejection(store: &Store, account: &Account, status: u16, body: Value) -> bool {
    let raw = body.to_string();
    openai_health::observe(
        store,
        account,
        openai_health::Rejection {
            status,
            headers: &HeaderMap::new(),
            raw: &raw,
            json: &body,
            message: "synthetic revoked",
            capacity: false,
        },
    )
    .await
    .ok()
    .unwrap()
}

#[test]
fn fingerprint_history_does_not_disable_http_chat_or_socket_dispatch() {
    let mut extra = json!({"upstream_model_catalog":{"catalog":{"models":["gpt-6.2-sol"]}}});
    let fields = extra.as_object_mut().unwrap();
    assert!(http_mode(fields, false));
    for result in [
        json!({"status":"completed","result":{"decision":"reject"}}),
        json!({"status":"failed","error":"insufficient_samples"}),
        json!({"status":"completed","result":{"decision":"accept","accepted_model":"gpt-6.2-sol"}}),
    ] {
        fields.insert("model_fingerprint".into(), result);
        assert!(http_mode(fields, false));
        assert!(known_policy(fields, true, "openai", false));
        assert!(known_policy(fields, false, "openai", true));
    }
    fields.insert("unknown_transport_policy".into(), Value::Bool(true));
    assert!(!http_mode(fields, false));
    fields.remove("unknown_transport_policy");
    fields.insert("upstream_model_catalog".into(), Value::Bool(true));
    assert!(!http_mode(fields, false));
}

#[tokio::test]
async fn fingerprint_hold_is_checked_even_when_due_for_retest() {
    let (_dir, store) = fixture(
        json!({"access_token":"synthetic-access","chatgpt_account_id":"synthetic-workspace"}),
    )
    .await;
    let socket = |continuation| Transport::WebSocket {
        require_passthrough: false,
        allow_http_bridge: false,
        origin: None,
        excluded: &[],
        held_slot: continuation,
        continuation,
    };
    assert!(route(&store, MODEL).await.is_some());
    assert!(
        route_for(&store, MODEL, socket(Some("child")))
            .await
            .is_some()
    );
    sqlx::query(
        "UPDATE upstream_account_data SET fingerprint_cooldown_until_us=1 WHERE account_id='child'",
    )
    .execute(&store.0)
    .await
    .unwrap();
    assert!(route(&store, MODEL).await.is_none());
    assert!(route_for(&store, MODEL, socket(None)).await.is_none());
    assert!(
        route_for(&store, MODEL, socket(Some("child")))
            .await
            .is_none()
    );
    sqlx::query("UPDATE upstream_account_data SET fingerprint_cooldown_until_us=NULL WHERE account_id='child'")
        .execute(&store.0).await.unwrap();
    assert!(route(&store, MODEL).await.is_some());
    assert!(
        route_for(&store, MODEL, socket(Some("child")))
            .await
            .is_some()
    );
}

#[tokio::test]
async fn child_routes_using_parent_identity_and_survives_global_rate_limit() {
    let (_dir, store) = fixture(
        json!({"access_token":"synthetic-access","chatgpt_account_id":"synthetic-workspace"}),
    )
    .await;
    let socket = || Transport::WebSocket {
        require_passthrough: false,
        allow_http_bridge: false,
        origin: None,
        excluded: &[],
        held_slot: None,
        continuation: None,
    };
    let native = route_for(&store, MODEL, socket()).await.unwrap();
    assert_eq!(native.ws_mode, crate::gemini_config::WsMode::Pool);
    assert_eq!(native.id, "child");
    assert_eq!(native.credential_owner().0, "parent");
    assert_eq!(
        native.destination.url.as_str(),
        "https://chatgpt.com/backend-api/codex/responses"
    );
    assert!(route_for(&store, "gpt-5.3-codex", socket()).await.is_none());
    let account = route(&store, MODEL).await.unwrap();
    assert_eq!(account.id, "child");
    assert_eq!(account.credential_owner().0, "parent");
    assert_ne!(account.credential_owner().1, account.credential_tag);
    assert!(account.token.as_ref().unwrap() == "Bearer synthetic-access");
    assert!(account.overrides["chatgpt-account-id"] == "synthetic-workspace");
    assert_eq!(
        account.messages_namespace.as_deref(),
        Some("chatgpt:synthetic-workspace")
    );
    assert!(account.long_context_billing);
    assert!(route(&store, "gpt-5.3-codex").await.is_none());
    assert!(
        !rejection(
            &store,
            &account,
            429,
            json!({"error":{"resets_in_seconds":1800}})
        )
        .await
    );
    assert!(route(&store, MODEL).await.is_some());
    sqlx::query(
        "UPDATE upstream_account_data SET credential_tag=randomblob(32) WHERE account_id='parent'",
    )
    .execute(&store.0)
    .await
    .unwrap();
    let new_native = route_for(&store, MODEL, socket()).await.unwrap();
    assert_eq!(new_native.credential_tag, native.credential_tag);
    assert_ne!(new_native.credential_owner(), native.credential_owner());
    let body = json!({"error":{"code":"token_revoked"}});
    assert!(!rejection(&store, &account, 401, body.clone()).await);
    let rotated = route(&store, MODEL).await.unwrap();
    assert!(rotated.transient_key != account.transient_key);
    assert!(rejection(&store, &rotated, 401, body).await);
    let states: Vec<String> =
        sqlx::query_scalar("SELECT status FROM upstream_account_data ORDER BY account_id")
            .fetch_all(&store.0)
            .await
            .unwrap();
    assert_eq!(states, ["active", "error"]);
    assert!(route(&store, MODEL).await.is_none());
    assert!(route_for(&store, MODEL, socket()).await.is_none());
}

#[tokio::test]
async fn expired_shared_token_can_only_be_invalidated_through_the_child_group() {
    let (_dir, store) = fixture(json!({"access_token":"synthetic-expired","expires_at":1})).await;
    let account = route(&store, MODEL).await.unwrap();
    assert_eq!(account.oauth, Some(TokenState::Expired));
    resolve_token(&store, &account, None).await.ok().unwrap();
    assert!(route(&store, MODEL).await.is_some());
    resolve_token(&store, &account, Some(GROUP))
        .await
        .ok()
        .unwrap();
    assert!(route(&store, MODEL).await.is_none());
    let states: Vec<String> =
        sqlx::query_scalar("SELECT status FROM upstream_account_data ORDER BY account_id")
            .fetch_all(&store.0)
            .await
            .unwrap();
    assert_eq!(states, ["active", "error"]);
}

#[tokio::test]
async fn image_tool_rejection_keeps_the_text_account_schedulable_and_expires() {
    let (_dir, store) = fixture(
        json!({"access_token":"synthetic-access","chatgpt_account_id":"synthetic-workspace"}),
    )
    .await;
    let account = route(&store, MODEL).await.unwrap();
    openai_health::cool_image_tool(&store, &account)
        .await
        .ok()
        .unwrap();
    assert_eq!(route(&store, MODEL).await.unwrap().id, account.id);
    let envelope: Vec<u8> =
        sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
            .bind(&account.id)
            .fetch_one(&store.0)
            .await
            .unwrap();
    let private = crypto::open(&store.1, &account.id, &envelope).ok().unwrap();
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    assert!(crate::accounts::temp_rules::exact_model_blocked(
        private.extra.as_ref(),
        openai_health::IMAGE_FAMILY,
        now
    ));
    assert!(!crate::accounts::temp_rules::exact_model_blocked(
        private.extra.as_ref(),
        openai_health::IMAGE_FAMILY,
        now + 31 * 60 * 1_000_000
    ));
}

#[tokio::test]
async fn confirmed_parent_plan_repairs_the_oauth_tag_and_shadow_filter_atomically() {
    let (_dir, store) = fixture(json!({
        "access_token":"synthetic-access","chatgpt_account_id":"synthetic-workspace",
        "plan_type":"Team / Plus"
    }))
    .await;
    sqlx::raw_sql("UPDATE upstream_account_data SET schedulable=1,rate_limit_reset_at=NULL,overload_until=NULL,subscription_tier='old' WHERE account_id='parent';
        INSERT INTO upstream_account_groups(account_id,group_id) VALUES('parent','shadow-group')")
        .execute(&store.0).await.unwrap();
    let parent = route(&store, "gpt-5.3-codex").await.unwrap();
    assert_eq!(parent.id, "parent");
    let child_identity = || {
        sqlx::query_as::<_, (Vec<u8>, Vec<u8>)>(
            "SELECT envelope,credential_tag FROM upstream_account_data WHERE account_id='child'",
        )
        .fetch_one(&store.0)
    };
    let before = child_identity().await.unwrap();
    let body = json!({"error":{"type":"rate_limit_exceeded","plan_type":"team / plus","resets_in_seconds":30}});
    rejection(&store, &parent, 429, body).await;
    let (envelope, tag): (Vec<u8>, Vec<u8>) = sqlx::query_as(
        "SELECT envelope,credential_tag FROM upstream_account_data WHERE account_id='parent'",
    )
    .fetch_one(&store.0)
    .await
    .unwrap();
    let fields = crypto::open(&store.1, "parent", &envelope).ok().unwrap();
    assert_eq!(fields.credentials["plan_type"], "Team / Plus");
    assert_eq!(
        tag,
        crypto::credential_tag(&store.1, "openai", "oauth", &fields.credentials)
            .ok()
            .unwrap()
    );
    assert_eq!(child_identity().await.unwrap(), before);
    // The previous credential tag can no longer publish a late plan after the repair.
    rejection(
        &store,
        &parent,
        429,
        json!({"error":{"type":"usage_limit_reached","plan_type":"stale"}}),
    )
    .await;
    let tiers: Vec<String> = sqlx::query_scalar(
        "SELECT subscription_tier FROM upstream_account_data ORDER BY account_id",
    )
    .fetch_all(&store.0)
    .await
    .unwrap();
    assert_eq!(tiers, ["team_plus", "team_plus"]);
    let notified: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM account_scheduler_events WHERE account_id='child' AND event_type='account_changed')")
        .fetch_one(&store.0).await.unwrap();
    assert!(notified);
}
