use super::*;
#[path = "composite_ws.rs"]
mod composite;
#[path = "grok_ws.rs"]
mod grok;
use futures_util::{SinkExt, StreamExt};
use std::{net::SocketAddr, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::timeout,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

const GROUP: &str = "00000000-0000-7000-8000-000000000001";
type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;
async fn socket(url: &str, key: &str) -> Client {
    socket_with_headers(url, key, &[]).await
}
async fn socket_with_headers(url: &str, key: &str, headers: &[(&'static str, &str)]) -> Client {
    let mut req = url.into_client_request().unwrap();
    req.headers_mut().insert("x-api-key", key.parse().unwrap());
    req.headers_mut()
        .insert("cookie", "private-panel-fixture".parse().unwrap());
    for &(name, value) in headers {
        req.headers_mut().insert(name, value.parse().unwrap());
    }
    connect_async(req).await.unwrap().0
}
async fn data(c: &mut Client) -> Value {
    let frame = timeout(Duration::from_secs(3), c.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_str(frame.to_text().unwrap()).unwrap()
}
fn warmup() -> Message {
    Message::text(
        json!({"type":"response.create","generate":false,"model":"demo","input":[]}).to_string(),
    )
}

#[tokio::test]
async fn ws_receipt_recovery_splits_cache_and_preserves_the_protocol_in_history() {
    let (dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"metered","quota":5,"rate_limit_5h":1,"group_id":GROUP})),
        user["access_token"].as_str(),
    )
    .await;
    let (_,added)=api(&app,"POST","admin/accounts/data",Some(json!({"data":{"proxies":[],"accounts":[{"name":"metered","type":"apikey","platform":"openai","credentials":{"api_key":uuid::Uuid::now_v7().to_string()}}]}})),admin["access_token"].as_str()).await;
    assert_eq!(added["data"]["account_created"], 1);
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b';").execute(&db).await.unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,explicit_id,model,requested_model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,cached_input,tariff,base_cost,actual_cost) SELECT ?,'b',?,id,?,randomblob(32),randomblob(32),1,'gpt-4.1-mini','gpt-4.1-mini',100000000,10000,1,1,'UTC','0.01',unixepoch()*1000000,'metered',unixepoch()*1000000,80,10,20,'responses-mini-v1','0.00005000','0.00005000' FROM upstream_accounts").bind(&id).bind(k["data"]["id"].as_str().unwrap()).bind(GROUP).execute(&db).await.unwrap();
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap();
    for _ in 0..2 {
        easyapi::recover_message_charges(&store).await.unwrap();
    }
    let bills:(String,String,String,i64,i64)=sqlx::query_as("SELECT recharge_balance,quota_used,usage_5h,(SELECT count(*) FROM usage_cost_events),(SELECT count(*) FROM wallet_usage_debits) FROM wallet_balances JOIN personal_keys USING(user_id) WHERE user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!(
        bills,
        (
            "0.99995000".into(),
            "0.00005000".into(),
            "0.00005000".into(),
            1,
            1
        )
    );
    let (status, list) = api(
        &app,
        "GET",
        "usage?request_type=ws_v2",
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let row = &list["data"]["items"][0];
    assert_eq!(row["inbound_endpoint"], "/v1/responses");
    assert_eq!(row["stream"], true);
    assert_eq!(row["openai_ws_mode"], true);
    for (k, v) in [
        ("input_tokens", 80),
        ("cache_read_tokens", 20),
        ("output_tokens", 10),
    ] {
        assert_eq!(row[k], v)
    }
    for (k, v) in [
        ("input_cost", 0.000032),
        ("cache_read_cost", 0.000002),
        ("output_cost", 0.000016),
        ("actual_cost", 0.00005),
    ] {
        assert_eq!(row[k].as_f64(), Some(v), "{k}")
    }
    let (status, list) = api(
        &app,
        "GET",
        "admin/usage?request_type=ws_v2",
        None,
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        list["data"]["items"][0]["upstream_endpoint"],
        "/v1/responses"
    );
}
#[tokio::test]
async fn realtime_counts_only_established_upstreams_and_releases_on_revocation() {
    let (dir, _, db) = fixture().await;
    let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", provider.local_addr().unwrap());
    let app = easyapi::router_with_transports(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(true, 1, Some(&origin)).unwrap(),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let (_, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"ws","group_id":GROUP})),
        user["access_token"].as_str(),
    )
    .await;
    let key = k["data"]["key"].as_str().unwrap();
    let secret = uuid::Uuid::now_v7().to_string();
    let (_,added)=api(&app,"POST","admin/accounts/data",Some(json!({"data":{"proxies":[],"accounts":[{"name":"ws","platform":"openai","type":"apikey","concurrency":1,"credentials":{"base_url":format!("{origin}/team/v3?tenant=fixture"),"api_key":secret,"model_mapping":{"demo":"demo-mapped"}},"extra":{"openai_apikey_responses_websockets_v2_mode":"ctx_pool","openai_apikey_responses_websockets_v2_enabled":true}}]}})),admin["access_token"].as_str()).await;
    assert_eq!(added["data"]["account_created"], 1);
    sqlx::raw_sql("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b';UPDATE groups SET platform='openai'; INSERT INTO upstream_account_groups(account_id,group_id) SELECT a.id,g.id FROM upstream_accounts a CROSS JOIN groups g;").execute(&db).await.unwrap();
    let get_http = async |personal: &str, origin: Option<&str>| {
        let mut req = Request::get("/v1/responses")
            .header("x-api-key", personal)
            .header("host", "127.0.0.1");
        if let Some(v) = origin {
            req = req.header("origin", v)
        }
        app.clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
            .as_u16()
    };
    assert_eq!(get_http("bad", None).await, 401);
    assert_eq!(get_http(key, None).await, 503);
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get_http(key, Some("https://unrelated.invalid")).await, 403);
    assert_eq!(get_http(key, None).await, 426);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("ws://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(
        axum::serve(
            listener,
            app.clone()
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .into_future(),
    );
    let metrics = async || {
        let (status, v) = api(
            &app,
            "GET",
            "admin/dashboard/realtime",
            None,
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(v["data"]["ws_pool_max_connections"], 1);
        v["data"]["ws_pool_connections"].as_i64().unwrap()
    };
    let (started, accepted) = oneshot::channel();
    let account_id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let account_path = format!("admin/accounts/{account_id}");
    let account_load = async || {
        api(
            &app,
            "GET",
            &account_path,
            None,
            admin["access_token"].as_str(),
        )
        .await
        .1["data"]["current_concurrency"]
            .as_u64()
            .unwrap()
    };
    let (resume, hold) = oneshot::channel();
    let mock = tokio::spawn(async move {
        let (tcp, _) = provider.accept().await.unwrap();
        started.send(()).unwrap();
        hold.await.unwrap();
        #[allow(clippy::result_large_err)]
        let verify =
            |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
             res: tokio_tungstenite::tungstenite::handshake::server::Response| {
                assert_eq!(req.uri(), "/team/v3/responses?tenant=fixture");
                assert!(req.headers()["authorization"] == format!("Bearer {secret}").as_str());
                assert_eq!(
                    req.headers()["openai-beta"],
                    "responses_websockets=2026-02-06"
                );
                assert!(
                    !req.headers().contains_key("cookie")
                        && !req.headers().contains_key("x-api-key")
                );
                Ok(res)
            };
        let mut conn = tokio_tungstenite::accept_hdr_async(tcp, verify)
            .await
            .unwrap();
        for i in 0..3 {
            let frame = conn.next().await.unwrap().unwrap();
            let v: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
            assert_eq!(
                v,
                json!({"type":"response.create","model":"demo-mapped","generate":false,"store":false,"input":[]})
            );
            conn.send(Message::text(json!({"type":"response.completed","response":{"id":format!("resp_{i}"),"status":"completed","usage":{"input_tokens":0},"metadata":{"private":"hidden"}}}).to_string())).await.unwrap();
        }
        assert!(!matches!(conn.next().await, Some(Ok(Message::Text(_)))));
    });
    let url = format!("{base}/v1/responses");
    for (message, reason) in [
        (Message::binary([0xff].to_vec()), "invalid JSON payload"),
        (
            Message::text(r#"{"type":"response.append","model":"demo"}"#),
            "response.append is not supported in ws v2; use response.create with previous_response_id",
        ),
    ] {
        let mut invalid = socket(&url, key).await;
        invalid.send(message).await.unwrap();
        let Some(Ok(Message::Close(Some(close)))) = timeout(Duration::from_secs(3), invalid.next())
            .await
            .unwrap()
        else {
            panic!("missing policy close");
        };
        assert_eq!(u16::from(close.code), 1008);
        assert_eq!(close.reason, reason);
    }
    let mut bad = socket(&format!("{base}/responses"), key).await;
    bad.send(Message::text(
        r#"{"type":"response.create","model":"demo"}"#,
    ))
    .await
    .unwrap();
    assert_eq!(data(&mut bad).await["type"], "error");
    drop(bad);
    sqlx::query("UPDATE users SET rpm_limit=2 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let rpm = async || {
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT minute,requests FROM gateway_rpm WHERE user_id='b' AND scope=''",
        )
        .fetch_one(&db)
        .await
        .unwrap()
    };
    let key_path = format!("keys/{}", k["data"]["id"].as_str().unwrap());
    let key_load = async || {
        let (status, detail) =
            api(&app, "GET", &key_path, None, user["access_token"].as_str()).await;
        assert_eq!(status, 200);
        detail["data"]["current_concurrency"].as_u64().unwrap()
    };
    let mut first = socket(&url, key).await;
    assert_eq!(key_load().await, 0);
    assert_eq!(metrics().await, 0);
    first.send(warmup()).await.unwrap();
    timeout(Duration::from_secs(3), accepted)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(metrics().await, 0);
    assert_eq!(key_load().await, 1);
    let initial_rpm = rpm().await;
    assert_eq!(initial_rpm.1, 1);
    let mut second = socket(&format!("{base}/backend-api/codex/responses"), key).await;
    assert_eq!(account_load().await, 1);
    second.send(warmup()).await.unwrap();
    let Some(Ok(Message::Close(Some(close)))) = timeout(Duration::from_secs(3), second.next())
        .await
        .unwrap()
    else {
        panic!("missing account concurrency close");
    };
    assert_eq!(u16::from(close.code), 1013);
    assert_eq!(close.reason, "account is busy, please retry later");
    let second_rpm = rpm().await;
    assert_eq!(
        second_rpm.1,
        if second_rpm.0 == initial_rpm.0 { 2 } else { 1 }
    );
    drop(second);
    assert_eq!(metrics().await, 0);
    resume.send(()).unwrap();
    assert_eq!(
        data(&mut first).await["response"],
        json!({"id":"resp_0","status":"completed","output":[]})
    );
    assert_eq!(metrics().await, 1);
    assert_eq!(account_load().await, 0);
    first
        .send(Message::binary(
            br#"{"generate":false,"input":[]}"#.as_slice(),
        ))
        .await
        .unwrap();
    assert_eq!(data(&mut first).await["response"]["id"], "resp_1");
    assert_eq!(rpm().await, second_rpm);
    sqlx::query("UPDATE users SET rpm_limit=1 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let mut limited = socket(&url, key).await;
    limited.send(warmup()).await.unwrap();
    let result = timeout(Duration::from_secs(3), limited.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let latest = rpm().await;
    if latest.0 == second_rpm.0 {
        assert_eq!(
            serde_json::from_str::<Value>(result.to_text().unwrap()).unwrap()["status"],
            429
        );
        assert_eq!(latest.1, second_rpm.1 + 1);
    } else {
        let Message::Close(Some(close)) = result else {
            panic!("missing pool capacity close")
        };
        assert_eq!(u16::from(close.code), 1013);
        assert_eq!(
            close.reason,
            "upstream websocket is busy, please retry later"
        );
        assert_eq!(latest.1, 1);
    }
    drop(limited);
    sqlx::query("UPDATE users SET rpm_limit=0 WHERE id='b'")
        .execute(&db)
        .await
        .unwrap();
    let idle = socket(&url, key).await;
    let mut pool_full = socket(&url, key).await;
    pool_full.send(warmup()).await.unwrap();
    let Some(Ok(Message::Close(Some(close)))) = timeout(Duration::from_secs(3), pool_full.next())
        .await
        .unwrap()
    else {
        panic!("missing global pool capacity close");
    };
    assert_eq!(u16::from(close.code), 1013);
    assert_eq!(
        close.reason,
        "upstream websocket is busy, please retry later"
    );
    drop(idle);
    assert_eq!(account_load().await, 0);
    assert_eq!(metrics().await, 1);
    // The same mock upstream must receive the next turn without another TCP accept.
    first.close(None).await.unwrap();
    let _ = timeout(Duration::from_secs(3), first.next()).await.unwrap();
    let mut resumed = socket(&url, key).await;
    resumed.send(warmup()).await.unwrap();
    assert_eq!(data(&mut resumed).await["response"]["id"], "resp_2");
    assert_eq!(metrics().await, 1);

    assert_eq!(
        api(
            &app,
            "DELETE",
            &format!("keys/{}", k["data"]["id"].as_str().unwrap()),
            None,
            user["access_token"].as_str()
        )
        .await
        .0,
        200
    );
    resumed.send(warmup()).await.unwrap();
    assert_eq!(data(&mut resumed).await["error"]["code"], "INVALID_API_KEY");
    assert_eq!(metrics().await, 0);
    timeout(Duration::from_secs(3), mock)
        .await
        .unwrap()
        .unwrap();
    server.abort();
    assert_eq!(account_load().await, 0);
    let bills:(String,i64,i64)=sqlx::query_as("SELECT recharge_balance,(SELECT count(*) FROM message_calls),(SELECT count(*) FROM usage_cost_events) FROM wallet_balances WHERE user_id='b'").fetch_one(&db).await.unwrap();
    assert_eq!(bills, ("1.00000000".into(), 0, 0));
}

#[tokio::test]
async fn paid_ws_rechecks_threshold_after_dial_without_charging_or_sending() {
    let (dir, _, db) = native_fixture().await;
    let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", provider.local_addr().unwrap());
    let app = easyapi::router_with_transports(
        easyapi::Store::open(&dir.path().join("app.sqlite"))
            .await
            .unwrap(),
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(false, 2, Some(&origin))
            .unwrap()
            .with_paid_text(true),
    )
    .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    sqlx::raw_sql("UPDATE groups SET platform='openai';UPDATE users SET rpm_limit=15 WHERE id='b';UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let reset: i64 = sqlx::query_scalar("SELECT unixepoch()+3600")
        .fetch_one(&db)
        .await
        .unwrap();
    let (s,_) = api(&app,"POST","admin/accounts",Some(json!({"name":"ws threshold","platform":"openai","type":"apikey","group_ids":[GROUP],
        "credentials":{"base_url":origin,"api_key":"synthetic","account_scheduling_threshold":100},
        "extra":{"responses_websockets_v2_enabled":true,"codex_5h_used_percent":90,"codex_5h_reset_at":reset}})),jwt).await;
    assert_eq!(s, 200);
    let (s, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"ws threshold","group_id":GROUP})),
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(s, 200);
    let key = k["data"]["key"].as_str().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/v1/responses", listener.local_addr().unwrap());
    let gateway = tokio::spawn(
        axum::serve(
            listener,
            app.clone()
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .into_future(),
    );
    let frame = || {
        Message::text(json!({"type":"response.create","model":"gpt-4.1-mini","input":"fixture","max_output_tokens":8}).to_string())
    };
    let ops = "admin/ops/advanced-settings";
    let (_, initial) = api(&app, "GET", ops, None, jwt).await;
    let mut updated = initial["data"].clone();
    updated["openai_account_quota_auto_pause"]["default_threshold_5h"] = json!(0.85);
    assert_eq!(api(&app, "PUT", ops, Some(updated), jwt).await.0, 200);
    let mut denied = socket(&url, key).await;
    denied.send(frame()).await.unwrap();
    assert_eq!(data(&mut denied).await["status"], 503);
    assert!(
        timeout(Duration::from_millis(50), provider.accept())
            .await
            .is_err()
    );
    let paused: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM upstream_account_data WHERE temp_unschedulable_until IS NOT NULL",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(paused, 0);
    assert_eq!(
        api(&app, "PUT", ops, Some(initial["data"].clone()), jwt)
            .await
            .0,
        200
    );
    drop(denied);
    // Freeze D at the start of this turn. Increasing D during the handshake
    // must not make the newly raised account cost eligible for the same turn.
    sqlx::query("UPDATE groups SET rate_units=10000,admin_config=json_set(admin_config,'$.profit_control_enabled',json('true')) WHERE id=?")
        .bind(GROUP).execute(&db).await.unwrap();
    let mut repriced = socket(&url, key).await;
    repriced.send(frame()).await.unwrap();
    let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
        .await
        .unwrap()
        .unwrap();
    sqlx::raw_sql(
        "UPDATE upstream_account_data SET rate_units=10001; UPDATE groups SET rate_units=20000",
    )
    .execute(&db)
    .await
    .unwrap();
    let mut peer = tokio_tungstenite::accept_async(tcp).await.unwrap();
    assert_eq!(data(&mut repriced).await["status"], 503);
    assert!(!matches!(
        timeout(Duration::from_secs(3), peer.next()).await.unwrap(),
        Some(Ok(Message::Text(_)))
    ));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    drop(repriced);
    let mut client = socket(&url, key).await;
    client.send(frame()).await.unwrap();
    let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
        .await
        .unwrap()
        .unwrap();
    let id: String = sqlx::query_scalar("SELECT id FROM upstream_accounts")
        .fetch_one(&db)
        .await
        .unwrap();
    let (s, _) = api(
        &app,
        "PUT",
        &format!("admin/accounts/{id}"),
        Some(json!({"credentials":{"base_url":origin,"account_scheduling_threshold":80}})),
        jwt,
    )
    .await;
    assert_eq!(s, 200);
    let mut upstream = tokio_tungstenite::accept_async(tcp).await.unwrap();
    assert_eq!(data(&mut client).await["status"], 503);
    assert!(!matches!(
        timeout(Duration::from_secs(3), upstream.next())
            .await
            .unwrap(),
        Some(Ok(Message::Text(_)))
    ));
    let mut retry = socket(&url, key).await;
    retry.send(frame()).await.unwrap();
    assert_eq!(data(&mut retry).await["status"], 503);
    assert!(
        timeout(Duration::from_millis(50), provider.accept())
            .await
            .is_err()
    );
    let state:(Option<i64>,i64,i64,i64,String)=sqlx::query_as("SELECT d.temp_unschedulable_until,(SELECT count(*) FROM message_calls),(SELECT count(*) FROM usage_cost_events),(SELECT count(*) FROM gateway_rpm),(SELECT recharge_balance FROM wallet_balances WHERE user_id='b') FROM upstream_account_data d WHERE account_id=?")
        .bind(id).fetch_one(&db).await.unwrap();
    assert_eq!(state, (Some(reset), 0, 0, 1, "1.00000000".into()));
    // A new socket can move before any model frame has been forwarded.
    // The older account remains paused throughout this case.
    let alternate = uuid::Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO groups(id,name,platform,rate_units,config,admin_config)
        SELECT ?,'Fallback','openai',30000,config,admin_config FROM groups WHERE id=?",
    )
    .bind(&alternate)
    .bind(GROUP)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("UPDATE personal_keys SET ordered_groups=? WHERE id=?")
        .bind(json!([GROUP, alternate]).to_string())
        .bind(k["data"]["id"].as_str().unwrap())
        .execute(&db)
        .await
        .unwrap();
    let mut pool = Vec::new();
    for (name, priority, group) in [("first", 1, GROUP), ("replacement", 20, alternate.as_str())] {
        let (status, created) = api(&app, "POST", "admin/accounts", Some(json!({
            "name":name,"platform":"openai","type":"apikey","group_ids":[group],"priority":priority,
            "rate_multiplier":2,"credentials":{"base_url":origin,"api_key":format!("synthetic-{name}")},
            "extra":{"responses_websockets_v2_enabled":true}
        })), jwt).await;
        assert_eq!(status, 200, "{created}");
        pool.push(created["data"]["id"].as_str().unwrap().to_owned());
    }
    let session_headers = [("session-id", "fixture-profit-affinity")];
    let mut switched = socket_with_headers(&url, key, &session_headers).await;
    switched.send(frame()).await.unwrap();
    let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE upstream_account_data SET rate_units=20001 WHERE account_id=?")
        .bind(&pool[0])
        .execute(&db)
        .await
        .unwrap();
    let mut first = tokio_tungstenite::accept_async(tcp).await.unwrap();
    let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
        .await
        .unwrap()
        .unwrap();
    assert!(!matches!(
        timeout(Duration::from_secs(3), first.next()).await.unwrap(),
        Some(Ok(Message::Text(_)))
    ));
    // A better candidate becomes eligible during the replacement handshake.
    // Keep the valid held account, even though a new selection would rank this peer first.
    let (status, peer) = api(&app, "POST", "admin/accounts", Some(json!({
        "name":"later peer","platform":"openai","type":"apikey","group_ids":[alternate],"priority":1,
        "rate_multiplier":1,"credentials":{"base_url":origin,"api_key":"synthetic-later"},
        "extra":{"responses_websockets_v2_enabled":true}
    })), jwt).await;
    assert_eq!(status, 200, "{peer}");
    let mut replacement = tokio_tungstenite::accept_async(tcp).await.unwrap();
    let sent = timeout(Duration::from_secs(3), replacement.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(sent.to_text().unwrap()).unwrap()["type"],
        "response.create"
    );
    replacement
        .send(Message::text(
            json!({"type":"response.completed","response":{
                "id":"resp_switched","status":"completed","model":"gpt-4.1-mini",
                "usage":{"input_tokens":10,"output_tokens":2}
            }})
            .to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(data(&mut switched).await["type"], "response.completed");
    // This successful native acquire has room for one spare. The rejected
    // handshakes above did not warm the pool. A spare performs only the upgrade.
    let (spare, _) = timeout(Duration::from_secs(3), provider.accept())
        .await
        .unwrap()
        .unwrap();
    let mut spare = tokio_tungstenite::accept_async(spare).await.unwrap();
    assert!(
        timeout(Duration::from_millis(100), spare.next())
            .await
            .is_err()
    );
    let (status, stats) = api(&app, "GET", "admin/dashboard/realtime", None, jwt).await;
    assert_eq!(status, 200);
    assert_eq!(stats["data"]["ws_pool_connections"], 2);
    let charged: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT account_id,group_id,rate_e8,(SELECT count(*) FROM wallet_usage_debits d
         WHERE d.key_id=m.key_id AND d.request_tag=m.request_tag) FROM message_calls m WHERE state='settled'",
    ).fetch_all(&db).await.unwrap();
    assert_eq!(
        charged,
        vec![(pool[1].clone(), alternate.clone(), 300_000_000, 1)]
    );
    // Keep the first socket in use so another connection with the same
    // admission identity can only reach the provider through the spare.
    sqlx::query("UPDATE upstream_account_data SET schedulable=0 WHERE account_id=?")
        .bind(&pool[0])
        .execute(&db)
        .await
        .unwrap();
    let peer_id = peer["data"]["id"].as_str().unwrap();
    sqlx::query("UPDATE upstream_account_data SET rate_units=30001 WHERE account_id=?")
        .bind(peer_id)
        .execute(&db)
        .await
        .unwrap();
    let prior: (Vec<u8>, i64, i64) = sqlx::query_as(
        "UPDATE openai_search_sessions SET account_id=?,priority_until=unixepoch()+800,expires_at=unixepoch()+1200
         WHERE group_id=? AND account_id=? RETURNING session_tag,priority_until,expires_at",
    ).bind(peer_id).bind(&alternate).bind(&pool[1]).fetch_one(&db).await.unwrap();
    let mut reuse = socket_with_headers(&url, key, &session_headers).await;
    reuse
        .send(Message::text(
            json!({"type":"response.create","model":"gpt-4.1-mini",
        "input":"reuse fixture","max_output_tokens":8})
            .to_string(),
        ))
        .await
        .unwrap();
    let request = timeout(Duration::from_secs(3), spare.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(request.to_text().unwrap()).unwrap()["input"],
        "reuse fixture"
    );
    spare
        .send(Message::text(
            json!({"type":"response.completed","response":{
        "id":"resp_spare","status":"completed","model":"gpt-4.1-mini",
        "usage":{"input_tokens":10,"output_tokens":2}}})
            .to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(data(&mut reuse).await["response"]["id"], "resp_spare");
    let settled: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM message_calls WHERE account_id=? AND state='settled'",
    )
    .bind(&pool[1])
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(settled, 2);
    let kept: (String, i64, i64) = sqlx::query_as(
        "SELECT account_id,priority_until,expires_at FROM openai_search_sessions WHERE group_id=? AND session_tag=?",
    ).bind(&alternate).bind(&prior.0).fetch_one(&db).await.unwrap();
    assert_eq!(kept, (peer_id.to_owned(), prior.1, prior.2));
    // Retire the second physical socket, leaving the origin of resp_switched live.
    spare.close(None).await.unwrap();
    let _ = timeout(Duration::from_secs(3), reuse.next()).await.unwrap();
    // A settled anchor belongs to the more expensive group. The primary
    // account now qualifies again. Rebuild using only the supplied call and
    // output while the original upstream socket is still in use.
    sqlx::query(
        "UPDATE upstream_account_data SET schedulable=1,rate_units=20000 WHERE account_id=?",
    )
    .bind(&pool[0])
    .execute(&db)
    .await
    .unwrap();
    let mut moved = socket(&url, key).await;
    let supplied = json!([{"type":"function_call","call_id":"call_local","name":"clock","arguments":"{}"},
        {"type":"function_call_output","call_id":"call_local","output":"12:00"}]);
    moved
        .send(Message::text(
            json!({"type":"response.create","model":"gpt-4.1-mini",
        "previous_response_id":"resp_switched","input":supplied,"max_output_tokens":8})
            .to_string(),
        ))
        .await
        .unwrap();
    let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
        .await
        .unwrap()
        .unwrap();
    let mut new_peer = tokio_tungstenite::accept_async(tcp).await.unwrap();
    let sent = timeout(Duration::from_secs(3), new_peer.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let sent: Value = serde_json::from_str(sent.to_text().unwrap()).unwrap();
    assert!(sent.get("previous_response_id").is_none());
    assert_eq!(sent["input"], supplied);
    new_peer
        .send(Message::text(
            json!({"type":"response.completed","response":{
        "id":"resp_rebuilt","status":"completed","model":"gpt-4.1-mini",
        "usage":{"input_tokens":10,"output_tokens":2}}})
            .to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(data(&mut moved).await["response"]["id"], "resp_rebuilt");
    let charged_on_primary: i64 = sqlx::query_scalar("SELECT count(*) FROM message_calls m JOIN wallet_usage_debits d
        ON d.key_id=m.key_id AND d.request_tag=m.request_tag WHERE m.state='settled' AND m.account_id=? AND m.group_id=?")
        .bind(&pool[0]).bind(GROUP).fetch_one(&db).await.unwrap();
    assert_eq!(charged_on_primary, 1);
    gateway.abort();
}

#[tokio::test]
async fn oauth_bridge_reselects_after_expiry_and_applies_policy_before_spending() {
    let Some(cache) = private_price_cache() else {
        return;
    };
    const MODEL: &str = "gpt-4.1-mini";
    const UPSTREAM_MODEL: &str = "gpt-4.1-nano";
    let price = json!({"input_cost_per_token":0.000001,"output_cost_per_token":0.000002});
    std::fs::write(
        cache.join("config.yaml"),
        "pricing: {}\ngateway:\n  openai_ws:\n    mode_router_v2_enabled: true\n",
    )
    .unwrap();
    std::fs::write(
        cache.join("model_pricing.json"),
        json!({(MODEL):price, (UPSTREAM_MODEL):price}).to_string(),
    )
    .unwrap();
    let (dir, _, db) = fixture().await;
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap()
        .with_legacy_gemini_config()
        .unwrap();
    store.initialize_model_prices().await;
    let app = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(true, 1, None)
            .unwrap()
            .with_paid_text(true),
    )
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        UPDATE groups SET platform='openai';
        UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'",
    )
    .execute(&db)
    .await
    .unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let user = login(&app, "b").await;
    let (port, stop, proxy) = super::responses_http::reject_codex_tunnel().await;
    let (status, saved_proxy) = api(
        &app,
        "POST",
        "admin/proxies",
        Some(json!({
            "name":"offline WS","protocol":"http","host":"127.0.0.1","port":port
        })),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let mut ids = Vec::new();
    for (priority, expiry) in [(1, "1"), (2, "2099-01-01T00:00:00Z")] {
        let (status, saved) = api(&app, "POST", "admin/accounts", Some(json!({
            "name":format!("bridge-{priority}"), "platform":"openai","type":"oauth","group_ids":[GROUP],
            "priority":priority,"concurrency":2,"proxy_id":saved_proxy["data"]["id"],
            "credentials":{"access_token":"fixture-offline", "expires_at":expiry, "model_mapping":{(MODEL):UPSTREAM_MODEL}},
            "extra":{"openai_oauth_responses_websockets_v2_mode":"http_bridge","openai_passthrough":true}
        })), jwt).await;
        assert_eq!(status, 200);
        ids.push(saved["data"]["id"].as_str().unwrap().to_owned());
    }
    let policy = json!({"rules":[{"scope":"oauth","service_tier":"priority","model_whitelist":[UPSTREAM_MODEL],"action":"block","error_message":"offline policy","fallback_action":"block","fallback_error_message":"wrong model"},
        {"scope":"apikey","action":"block","error_message":"wrong scope"}]});
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"openai_fast_policy_settings":policy})),
            jwt
        )
        .await
        .0,
        200
    );
    let (status, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"bridge","group_id":GROUP})),
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/v1/responses", listener.local_addr().unwrap());
    let gateway = tokio::spawn(
        axum::serve(
            listener,
            app.clone()
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .into_future(),
    );
    for mode in ["http_bridge", "passthrough", "ctx_pool", "dedicated"] {
        let (status, _) = api(&app, "PUT", &format!("admin/accounts/{}", ids[1]),
            Some(json!({"extra":{"openai_oauth_responses_websockets_v2_mode":mode,"openai_passthrough":true}})),jwt).await;
        assert_eq!(status, 200);
        let mut client = socket(&url, key["data"]["key"].as_str().unwrap()).await;
        client.send(Message::text(json!({"type":"response.create","model":MODEL,"input":"offline","service_tier":"priority","max_output_tokens":1}).to_string())).await.unwrap();
        let event = data(&mut client).await;
        assert_eq!(event["error"]["code"], "policy_violation");
        assert_eq!(event["error"]["message"], "offline policy");
    }
    // The final account mode dials a dedicated socket. Refusing CONNECT must
    // fail before the first model frame and before any charge is reserved.
    let mut client = socket(&url, key["data"]["key"].as_str().unwrap()).await;
    let frame =
        json!({"type":"response.create","model":MODEL,"input":"offline","max_output_tokens":1});
    client.send(Message::text(frame.to_string())).await.unwrap();
    let failed = data(&mut client).await;
    assert_eq!(failed["status"], 502);
    assert_eq!(failed["error"]["code"], "upstream_error");
    stop.send(()).unwrap();
    assert!(proxy.await.unwrap() > 0);
    let state: (String, i64, i64, String) = sqlx::query_as(
        "SELECT status,
        (SELECT count(*) FROM message_calls),(SELECT count(*) FROM usage_cost_events),
        (SELECT recharge_balance FROM wallet_balances WHERE user_id='b')
        FROM upstream_account_data WHERE account_id=?",
    )
    .bind(&ids[0])
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(state, ("error".into(), 0, 0, "1.00000000".into()));
    gateway.abort();
}

#[tokio::test]
async fn passthrough_keeps_one_socket_and_bills_using_the_updated_session_model() {
    let Some(cache) = private_price_cache() else {
        return;
    };
    const FIRST: &str = "gpt-4.1-mini";
    const SECOND: &str = "gpt-4.1-nano";
    let price = json!({"input_cost_per_token":0.000001,"output_cost_per_token":0.000002});
    std::fs::write(
        cache.join("model_pricing.json"),
        json!({(FIRST):price,(SECOND):price}).to_string(),
    )
    .unwrap();
    std::fs::write(cache.join("config.yaml"), "pricing: {}\ngateway:\n  openai_ws:\n    mode_router_v2_enabled: true\n    http_bridge_threshold_bytes: 1\n").unwrap();
    let (dir, _, db) = native_fixture().await;
    let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", provider.local_addr().unwrap());
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap()
        .with_legacy_gemini_config()
        .unwrap();
    store.initialize_model_prices().await;
    let app = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(true, 1, Some(&origin))
            .unwrap()
            .with_paid_text(true),
    )
    .unwrap();
    sqlx::raw_sql("UPDATE groups SET platform='openai',config=json_set(config,'$.allow_image_generation',json('false')); UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let user = login(&app, "b").await;
    let (status, _) = api(
        &app,
        "POST",
        "admin/accounts",
        Some(json!({
            "platform":"openai","type":"apikey","name":"relay","group_ids":[GROUP],"concurrency":2,
            "credentials":{"api_key":"synthetic-relay-key","base_url":origin},
            "extra":{"openai_apikey_responses_websockets_v2_mode":"passthrough"}
        })),
        jwt,
    )
    .await;
    assert_eq!(status, 200);
    let policy = json!({"rules":[{"action":"block","scope":"apikey","model_whitelist":[SECOND],"service_tier":"priority","error_message":"fixture session model","fallback_action":"pass"}]});
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/settings",
            Some(json!({"openai_fast_policy_settings":policy,"risk_control_enabled":true})),
            jwt
        )
        .await
        .0,
        200
    );
    let moderation = json!({"enabled":true,"mode":"pre_block","keyword_blocking_mode":"keyword_only","blocked_keywords":["fixture-denied-item"],"auto_ban_enabled":false,"email_on_hit":false,"block_status":422});
    assert_eq!(
        api(
            &app,
            "PUT",
            "admin/risk-control/config",
            Some(moderation),
            jwt
        )
        .await
        .0,
        200
    );
    let (status, k) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"relay","group_id":GROUP})),
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/v1/responses", server.local_addr().unwrap());
    let gateway = tokio::spawn(
        axum::serve(
            server,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .into_future(),
    );
    let first = json!({"type":"response.create","model":FIRST,"input":[{"role":"user","content":[{"type":"input_audio","input_audio":{"format":"wav","data":"AAEC"}}]}],"metadata":{"client":"fixture"},"tools":[{"type":"function","name":"fixture_time","parameters":{"type":"object","properties":{}}}],"max_output_tokens":8});
    let key = k["data"]["key"].as_str().unwrap();
    for (status, reason) in [
        (400, "upstream websocket handshake rejected"),
        (403, "upstream websocket authentication failed"),
    ] {
        let mut rejected = socket(&url, key).await;
        rejected
            .send(Message::text(first.to_string()))
            .await
            .unwrap();
        let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
            .await
            .unwrap()
            .unwrap();
        #[allow(clippy::result_large_err)]
        let refuse =
            |_: &tokio_tungstenite::tungstenite::handshake::server::Request,
             _: tokio_tungstenite::tungstenite::handshake::server::Response| {
                Err(axum::http::Response::builder()
                    .status(status)
                    .body(Some("private provider detail".to_owned()))
                    .unwrap())
            };
        assert!(
            tokio_tungstenite::accept_hdr_async(tcp, refuse)
                .await
                .is_err()
        );
        let frame = timeout(Duration::from_secs(3), rejected.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let Message::Close(Some(close)) = frame else {
            panic!("expected handshake close")
        };
        assert_eq!(
            (u16::from(close.code), close.reason.as_str()),
            (1008, reason)
        );
    }
    let mut client = socket(&url, key).await;
    client.send(Message::text(first.to_string())).await.unwrap();
    let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
        .await
        .unwrap()
        .unwrap();
    let picture = json!({"type":"input_image","image_url":"https://example.invalid/fixture.png","detail":"low"});
    let active_item = json!({"type":"message","role":"user","id":"item_active","content":[{"type":"input_text","text":"fixture active"},picture,{"type":"input_audio","audio":"AAEC","transcript":"synthetic transcript"}]});
    let create =
        json!({"type":"conversation.item.create","previous_item_id":"root","item":active_item});
    client
        .send(Message::binary(create.to_string().into_bytes()))
        .await
        .unwrap();
    let mut remote = tokio_tungstenite::accept_async(tcp).await.unwrap();
    let terminal = |model: &str, id: &str| {
        json!({"type":"response.completed","event_id":"evt_fixture","response":{
            "id":id,"object":"response","model":model,"status":"completed","output":[],"usage":{"input_tokens":3,"output_tokens":1,"total_tokens":4}
        }})
    };
    async fn send_control(
        client: &mut Client,
        remote: &mut WebSocketStream<TcpStream>,
        request: &Value,
        binary: bool,
    ) {
        let text = request.to_string();
        client
            .send(if binary {
                Message::binary(text.into_bytes())
            } else {
                Message::text(text)
            })
            .await
            .unwrap();
        let frame = timeout(Duration::from_secs(3), remote.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(frame.is_binary(), binary);
        assert_eq!(
            serde_json::from_str::<Value>(frame.to_text().unwrap()).unwrap(),
            *request
        );
    }
    async fn item_control(
        client: &mut Client,
        remote: &mut WebSocketStream<TcpStream>,
        request: &Value,
        notice: &Value,
        binary: bool,
    ) {
        send_control(client, remote, request, binary).await;
        remote
            .send(Message::text(notice.to_string()))
            .await
            .unwrap();
        assert_eq!(data(client).await, *notice);
    }
    let file_picture = json!({"type":"input_image","file_id":"file-fixture"});
    let idle_item = json!({"type":"message","role":"user","content":[{"type":"input_text","text":"fixture idle"},file_picture,{"type":"input_audio","input_audio":{"format":"mp3","data":"AwQF"}}]});
    let answer = json!({"type":"message","role":"assistant","id":"msg_stream","content":[{"type":"output_text","text":"answer","annotations":[]}]});
    let final_answer = json!({"type":"message","role":"assistant","id":"msg_final","content":[{"type":"output_text","text":"end","annotations":[{"type":"file_citation","file_id":"file-fixture","index":0,"filename":"fixture.png"}]}]});
    let tool_call = json!({"id":"fc_fixture","type":"function_call","call_id":"call_fixture","name":"fixture_time","arguments":"{}","status":"completed"});
    let spoken = json!({"type":"message","role":"assistant","id":"msg_spoken","content":[{"type":"output_audio","transcript":"fixture reply","audio":"AQID"}]});
    for (index, (model, id)) in [(FIRST, "resp_one"), (SECOND, "resp_two")]
        .into_iter()
        .enumerate()
    {
        if index == 1 {
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"conversation.item.retrieve","item_id":"msg_final"}),
                &json!({"type":"conversation.item.retrieved","item":final_answer}),
                false,
            )
            .await;
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"conversation.item.retrieve","item_id":"fc_fixture"}),
                &json!({"type":"conversation.item.retrieved","item":tool_call}),
                false,
            )
            .await;
            let small_png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jWZkAAAAASUVORK5CYII=";
            let result = json!({"id":"result_fixture","type":"function_call_output","call_id":"call_fixture","output":[{"type":"input_text","text":"12:00"},{"type":"input_image","image_url":small_png},file_picture]});
            item_control(&mut client, &mut remote,
                &json!({"type":"conversation.item.create","previous_item_id":"fc_fixture","item":result}),
                &json!({"type":"conversation.item.created","item":result}), true).await;
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"conversation.item.retrieve","item_id":"result_fixture"}),
                &json!({"type":"conversation.item.retrieved","item":result}),
                false,
            )
            .await;
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"conversation.item.delete","item_id":"fc_fixture"}),
                &json!({"type":"conversation.item.deleted","item_id":"fc_fixture"}),
                false,
            )
            .await;
            for audio in ["AQ==", "AgM="] {
                send_control(
                    &mut client,
                    &mut remote,
                    &json!({"type":"input_audio_buffer.append","audio":audio}),
                    false,
                )
                .await;
            }
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"input_audio_buffer.commit"}),
                &json!({"type":"input_audio_buffer.committed","item_id":"buffered_fixture"}),
                true,
            )
            .await;
            item_control(&mut client,&mut remote,&json!({"type":"conversation.item.retrieve","item_id":"buffered_fixture"}),
                &json!({"type":"conversation.item.retrieved","item":{"type":"message","id":"buffered_fixture","role":"user","content":[{"type":"input_audio","audio":"AQID"}]}}), false).await;
            let mut assigned = idle_item.clone();
            assigned["id"] = json!("item_assigned");
            item_control(&mut client, &mut remote,
                &json!({"type":"conversation.item.create","previous_item_id":"msg_final","item":idle_item}),
                &json!({"type":"conversation.item.done","item":assigned}), false).await;
            // Only a confirmed audio part on this connection can receive transcription.
            for (item, part) in [("unknown", 2), ("item_assigned", 1)] {
                let wrong = json!({"type":"conversation.item.input_audio_transcription.completed","item_id":item,"content_index":part,"transcript":"unrelated"});
                remote.send(Message::text(wrong.to_string())).await.unwrap();
            }
            let transcribed = json!({"type":"conversation.item.input_audio_transcription.completed","item_id":"item_assigned","content_index":2,"transcript":"fixture result"});
            remote
                .send(Message::text(transcribed.to_string()))
                .await
                .unwrap();
            assert_eq!(data(&mut client).await, transcribed);
            // A late or unsolicited lookup must not reach the client ahead of the requested one.
            remote
                .send(Message::text(
                    json!({"type":"conversation.item.retrieved","item":active_item}).to_string(),
                ))
                .await
                .unwrap();
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"conversation.item.retrieve","item_id":"item_assigned"}),
                &json!({"type":"conversation.item.retrieved","item":assigned}),
                true,
            )
            .await;
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"conversation.item.delete","item_id":"item_active"}),
                &json!({"type":"conversation.item.deleted","item_id":"item_active"}),
                false,
            )
            .await;
            client
                .send(Message::binary(
                    json!({"type":"response.create","max_output_tokens":8,"response":{"output_modalities":["audio"]}})
                        .to_string()
                        .into_bytes(),
                ))
                .await
                .unwrap();
        }
        let wire = timeout(Duration::from_secs(3), remote.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let body: Value = serde_json::from_str(wire.to_text().unwrap()).unwrap();
        assert_eq!(wire.is_binary(), index == 1);
        assert_eq!(body["model"], model);
        assert!(body.get("store").is_none() && body.get("stream").is_none());
        if index == 0 {
            assert_eq!(body, first);
            assert!(
                timeout(Duration::from_millis(75), remote.next())
                    .await
                    .is_err()
            );
            let ready = json!({"type":"session.created","session":{"model":model}});
            remote.send(Message::text(ready.to_string())).await.unwrap();
            assert_eq!(data(&mut client).await, ready);
            let forwarded = timeout(Duration::from_secs(3), remote.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert!(forwarded.is_binary());
            assert_eq!(
                serde_json::from_str::<Value>(forwarded.to_text().unwrap()).unwrap(),
                create
            );
            let ack = json!({"type":"conversation.item.created","item":active_item});
            remote.send(Message::text(ack.to_string())).await.unwrap();
            assert_eq!(data(&mut client).await, ack);
            let manual = json!({"type":"realtime","output_modalities":["audio"],"audio":{
                "input":{"turn_detection":null,"format":{"type":"audio/pcm","rate":24000}},
                "output":{"format":{"type":"audio/pcmu"},"voice":"alloy","speed":1.25}
            }});
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"session.update","session":manual}),
                &json!({"type":"session.updated","session":manual}),
                false,
            )
            .await;
            send_control(
                &mut client,
                &mut remote,
                &json!({"type":"input_audio_buffer.append","audio":"BA=="}),
                true,
            )
            .await;
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"input_audio_buffer.clear"}),
                &json!({"type":"input_audio_buffer.cleared"}),
                false,
            )
            .await;
            let delta = json!({"type":"conversation.item.input_audio_transcription.delta","item_id":"item_active","content_index":2,"delta":"fixture"});
            remote.send(Message::text(delta.to_string())).await.unwrap();
            assert_eq!(data(&mut client).await, delta);
            let done = json!({"type":"response.output_item.done","response_id":id,"model":model,"output_index":0,"item":answer});
            remote.send(Message::text(done.to_string())).await.unwrap();
            assert_eq!(data(&mut client).await, done);
            let mut realtime_answer = answer.clone();
            realtime_answer["content"] = json!([{"type":"text","text":"answer"}]);
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"conversation.item.retrieve","item_id":"msg_stream"}),
                &json!({"type":"conversation.item.retrieved","item":realtime_answer}),
                true,
            )
            .await;
            item_control(
                &mut client,
                &mut remote,
                &json!({"type":"conversation.item.delete","item_id":"msg_stream"}),
                &json!({"type":"conversation.item.deleted","item_id":"msg_stream"}),
                false,
            )
            .await;
            let update = json!({"type":"session.update","session":{"model":SECOND}});
            client
                .send(Message::binary(update.to_string().into_bytes()))
                .await
                .unwrap();
            let updated = timeout(Duration::from_secs(3), remote.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert!(updated.is_binary());
            assert_eq!(
                serde_json::from_str::<Value>(updated.to_text().unwrap()).unwrap(),
                update
            );
            let notice = json!({"type":"session.updated","session":{"model":SECOND}});
            remote
                .send(Message::text(notice.to_string()))
                .await
                .unwrap();
            assert_eq!(data(&mut client).await, notice);
        }
        if index == 1 {
            assert!(body.get("input").is_none());
            assert_eq!(body["response"], json!({"output_modalities":["audio"]}));
            for mut event in [
                json!({"type":"response.output_audio.delta","delta":"AQID"}),
                json!({"type":"response.output_audio.done"}),
                json!({"type":"response.output_audio_transcript.done","transcript":"fixture reply"}),
            ] {
                event["response_id"] = id.into();
                remote.send(Message::text(event.to_string())).await.unwrap();
                assert_eq!(data(&mut client).await, event);
            }
            let notice = json!({"type":"error","error":{"code":"rate_limit_exceeded","type":"rate_limit_error"}});
            remote
                .send(Message::binary(notice.to_string().into_bytes()))
                .await
                .unwrap();
            assert_eq!(data(&mut client).await, notice);
        }
        let mut result = terminal(model, id);
        // The fixed relay also accepts envelope IDs. Keep the wire layout when
        // filling the internal billing receipt and account-specific continuation.
        let id_field = if index == 0 { "response_id" } else { "id" };
        result["response"].as_object_mut().unwrap().remove("status");
        result[id_field] = result["response"]
            .as_object_mut()
            .unwrap()
            .remove("id")
            .unwrap();
        if index == 0 {
            // The output item declared this turn's model before a session update.
            result["response"].as_object_mut().unwrap().remove("model");
            result["response"]["output"] = json!([answer, final_answer, tool_call]);
        } else {
            result["model"] = result["response"]
                .as_object_mut()
                .unwrap()
                .remove("model")
                .unwrap();
            result["response"]["usage"]["input_tokens_details"] = json!({
                "image_tokens":2,"audio_tokens":1,"cached_tokens":1,"cached_tokens_details":{"image_tokens":1,"audio_tokens":0}
            });
            result["response"]["usage"]["output_tokens_details"] =
                json!({"audio_tokens":1,"text_tokens":0});
            result["response"]["usage"]["input_token_details"] = json!({
                "image_tokens":2,"audio_tokens":1,"cached_tokens":1,"cached_tokens_details":{"image_tokens":1}
            });
            result["response"]["usage"]["output_token_details"] =
                json!({"audio_tokens":1,"text_tokens":0});
            result["response"]["output"] = json!([spoken]);
        }
        remote
            .send(Message::binary(result.to_string().into_bytes()))
            .await
            .unwrap();
        let out = timeout(Duration::from_secs(3), client.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(out.is_binary());
        let completed: Value = serde_json::from_str(out.to_text().unwrap()).unwrap();
        assert_eq!(completed["event_id"], "evt_fixture");
        assert_eq!(completed[id_field], id);
        assert!(completed["response"].get("status").is_none());
        assert!(completed["response"].get("id").is_none());
        assert!(completed["response"].get("model").is_none());
        assert_eq!(completed.get("model"), result.get("model"));
        if index == 1 {
            assert_eq!(completed["response"]["usage"], result["response"]["usage"]);
        }
    }
    send_control(
        &mut client,
        &mut remote,
        &json!({"type":"conversation.item.retrieve","item_id":"msg_spoken"}),
        false,
    )
    .await;
    let mut retrieved = json!({"type":"conversation.item.retrieved","item":spoken});
    retrieved["item"]["content"][0]["type"] = "audio".into();
    let mut mismatched = retrieved.clone();
    mismatched["item"]["content"][0]["audio"] = "BAUG".into();
    remote
        .send(Message::text(mismatched.to_string()))
        .await
        .unwrap();
    remote
        .send(Message::text(retrieved.to_string()))
        .await
        .unwrap();
    assert_eq!(data(&mut client).await, retrieved);
    let upstream_receipts: Vec<(Option<String>,String)> = sqlx::query_as(
        "SELECT upstream_request_id,metered_response_model FROM message_calls WHERE state='settled' ORDER BY created_us"
    ).fetch_all(&db).await.unwrap();
    assert_eq!(
        upstream_receipts,
        [(None, FIRST.into()), (None, SECOND.into())]
    );
    let settled_models: Vec<(String, String, i64, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT requested_model, model, input_tokens, cached_input, output_tokens, image_input_tokens, image_cached_tokens FROM message_calls WHERE state='settled' ORDER BY created_us"
    ).fetch_all(&db).await.unwrap();
    assert_eq!(
        settled_models,
        [
            (FIRST.into(), FIRST.into(), 3, 0, 1, 0, 0),
            (SECOND.into(), SECOND.into(), 2, 1, 1, 2, 1)
        ]
    );
    let idle_update =
        json!({"type":"session.update","event_id":"evt_idle","session":{"model":SECOND}});
    client
        .send(Message::text(idle_update.to_string()))
        .await
        .unwrap();
    let forwarded = timeout(Duration::from_secs(3), remote.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(forwarded.to_text().unwrap()).unwrap(),
        idle_update
    );
    client
        .send(Message::text(
            json!({"type":"response.create","service_tier":"priority","input":"blocked"})
                .to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(
        data(&mut client).await["error"]["message"],
        "fixture session model"
    );
    assert!(!matches!(
        timeout(Duration::from_secs(3), remote.next())
            .await
            .unwrap(),
        Some(Ok(Message::Text(_) | Message::Binary(_)))
    ));
    // A rejected control must not abandon the already-dispatched generation.
    for (control, response_id) in [
        (
            json!({"type":"session.update","session":{"model":""}}),
            "resp_after_rejection",
        ),
        (
            json!({"type":"conversation.item.create","item":{"type":"message","role":"user","content":[{"type":"input_audio","audio":"AAEC","transcript":"fixture-denied-item"}]}}),
            "resp_after_moderation",
        ),
        (
            json!({"type":"conversation.item.create","item":{"type":"function_call_output","call_id":"call_fixture",
                "output":[file_picture,{"type":"input_text","text":"fixture-denied-item"}]}}),
            "resp_tool_moderation",
        ),
        (
            json!({"type":"conversation.item.create","item":{"type":"message","role":"user","content":[{"type":"input_image","file_id":"file-unavailable"}]}}),
            "resp_file_rejection",
        ),
        (
            json!({"type":"conversation.item.retrieve","item_id":"msg_final"}),
            "resp_after_reconnect",
        ),
    ] {
        let mut rejected = socket(&url, key).await;
        rejected
            .send(Message::text(first.to_string()))
            .await
            .unwrap();
        let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
            .await
            .unwrap()
            .unwrap();
        let mut active = tokio_tungstenite::accept_async(tcp).await.unwrap();
        let frame = timeout(Duration::from_secs(3), active.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(frame.to_text().unwrap()).unwrap(),
            first
        );
        let ready = json!({"type":"session.created","session":{"model":FIRST}});
        active.send(Message::text(ready.to_string())).await.unwrap();
        assert_eq!(data(&mut rejected).await, ready);
        if response_id == "resp_tool_moderation" {
            let mut call_only = tool_call.clone();
            call_only.as_object_mut().unwrap().remove("id");
            let done = json!({"type":"response.output_item.done","item":call_only});
            active.send(Message::text(done.to_string())).await.unwrap();
            assert_eq!(data(&mut rejected).await, done);
        }
        if matches!(response_id, "resp_file_rejection" | "resp_tool_moderation") {
            let mut cited = final_answer.clone();
            if response_id == "resp_file_rejection" {
                cited["content"][0]["annotations"][0]["file_id"] = "file-unavailable".into();
            }
            let annotation = json!({"type":"response.output_text.annotation.added","item_id":"msg_final","annotation":cited["content"][0]["annotations"][0]});
            active
                .send(Message::text(annotation.to_string()))
                .await
                .unwrap();
            assert_eq!(data(&mut rejected).await, annotation);
        }
        rejected
            .send(Message::text(control.to_string()))
            .await
            .unwrap();
        if response_id == "resp_file_rejection" {
            let frame = timeout(Duration::from_secs(3), active.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(frame.to_text().unwrap()).unwrap(),
                control
            );
            let error = json!({"type":"error","status":400,"error":{"type":"invalid_request_error","code":"invalid_request_error","message":"private file lookup detail"}});
            active.send(Message::text(error.to_string())).await.unwrap();
            let rejected_file = data(&mut rejected).await;
            assert_eq!(rejected_file["type"], "error");
            assert_eq!(rejected_file["status"], 400);
            assert!(
                !rejected_file
                    .to_string()
                    .contains("private file lookup detail")
            );
        } else if control["type"] == "conversation.item.create" {
            assert_eq!(
                data(&mut rejected).await["error"]["code"],
                "content_policy_violation"
            );
        }
        if control["type"] == "conversation.item.retrieve" {
            assert_eq!(
                data(&mut rejected).await["error"]["code"],
                "invalid_request_error"
            );
        }
        let close = timeout(Duration::from_secs(3), rejected.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if control["type"] == "conversation.item.retrieve" {
            assert!(matches!(close, Message::Close(None)));
        } else {
            assert!(
                matches!(close, Message::Close(Some(reason)) if u16::from(reason.code) == 1008)
            );
        }
        let mut receipt = terminal(FIRST, response_id);
        if response_id == "resp_after_rejection" {
            receipt["type"] = "response.done".into();
            receipt["response"]["status"] = "cancelled".into();
        }
        if response_id == "resp_after_moderation" {
            receipt["type"] = "response.done".into();
            receipt["response"]["status"] = "failed".into();
            receipt["response"]["status_details"] = json!({"type":"failed","error":{"type":"server_error","message":"fixture provider failure"}});
        }
        if response_id == "resp_after_reconnect" {
            receipt["type"] = "response.done".into();
            let body = receipt["response"].as_object_mut().unwrap();
            body.remove("status");
            body.remove("model");
        }
        active
            .send(Message::text(receipt.to_string()))
            .await
            .unwrap();
        assert!(!matches!(
            timeout(Duration::from_secs(3), active.next())
                .await
                .unwrap(),
            Some(Ok(Message::Text(_) | Message::Binary(_)))
        ));
    }
    // Disconnect after the first upstream delivery. A late meter can still settle,
    // while repeated nonterminal notices cannot extend a disconnected session.
    for late_meter in [true, false] {
        let mut leaving = socket(&url, key).await;
        let mut request = first.clone();
        request["input"] = json!(if late_meter {
            "late meter"
        } else {
            "missing meter"
        });
        leaving
            .send(Message::text(request.to_string()))
            .await
            .unwrap();
        let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
            .await
            .unwrap()
            .unwrap();
        let mut active = tokio_tungstenite::accept_async(tcp).await.unwrap();
        let sent = timeout(Duration::from_secs(3), active.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(sent.to_text().unwrap()).unwrap(),
            request
        );
        let ready = json!({"type":"session.created","session":{"model":FIRST}});
        active.send(Message::text(ready.to_string())).await.unwrap();
        assert_eq!(data(&mut leaving).await, ready);
        leaving.send(Message::Close(None)).await.unwrap();
        if late_meter {
            tokio::time::sleep(Duration::from_millis(80)).await;
            let mut receipt = terminal(FIRST, "resp_drain");
            receipt["response"].as_object_mut().unwrap().remove("model");
            active
                .send(Message::text(receipt.to_string()))
                .await
                .unwrap();
        }
        let notice = json!({"type":"rate_limits.updated"});
        timeout(Duration::from_secs(3), async {
            loop {
                tokio::select! {
                    frame = active.next() => {
                        assert!(!matches!(frame, Some(Ok(Message::Text(_) | Message::Binary(_)))));
                        break;
                    }
                    _ = tokio::time::sleep(Duration::from_millis(100)), if !late_meter => {
                        if active.send(Message::text(notice.to_string())).await.is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .await
        .unwrap();
    }
    let mut limited = socket(&url, key).await;
    limited
        .send(Message::text(first.to_string()))
        .await
        .unwrap();
    let (tcp, _) = timeout(Duration::from_secs(3), provider.accept())
        .await
        .unwrap()
        .unwrap();
    let mut remote = tokio_tungstenite::accept_async(tcp).await.unwrap();
    let frame = timeout(Duration::from_secs(3), remote.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(frame.to_text().unwrap()).unwrap(),
        first
    );
    let denied = json!({"type":"error","error":{"code":"rate_limit_exceeded","type":"rate_limit_exceeded","resets_in_seconds":600}});
    remote
        .send(Message::text(denied.to_string()))
        .await
        .unwrap();
    assert_eq!(data(&mut limited).await["status"], 429);
    let pending: i64 =
        sqlx::query_scalar("SELECT count(*) FROM message_calls WHERE state='sending'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(pending, 1); // Only the disconnected turn without a meter remains unresolved.
    let (settled,charges):(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM message_calls WHERE state='settled'),(SELECT count(*) FROM usage_cost_events)").fetch_one(&db).await.unwrap();
    assert_eq!((settled, charges), (8, 8));
    let declarations: (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT response_model,metered_response_model FROM message_calls WHERE state='settled' ORDER BY created_us DESC LIMIT 1"
    ).fetch_one(&db).await.unwrap();
    assert_eq!(declarations, (None, None));
    gateway.abort();
}

#[tokio::test]
async fn api_key_http_bridge_replays_two_turns_and_drops_a_rejected_reservation() {
    bridge_session("http_bridge", None).await;
}

#[tokio::test]
async fn pooled_api_key_bridges_at_the_first_frame_threshold_and_keeps_the_transport() {
    bridge_session("ctx_pool", None).await;
}

#[tokio::test]
async fn simple_ws_rechecks_enabled_key_windows_between_turns() {
    bridge_session("http_bridge", Some(true)).await;
}

#[tokio::test]
async fn simple_ws_recovers_a_metered_turn_without_wallet_or_window_debits() {
    bridge_session("http_bridge", Some(false)).await;
}

async fn bridge_session(mode: &str, simple_windows: Option<bool>) {
    const MODEL: &str = "gpt-4.1-mini";
    let cache = match simple_windows {
        Some(enabled) => private_price_cache_with_env(&[
            ("RUN_MODE", "simple"),
            (
                "SIMPLE_MODE_KEY_RATE_LIMIT_ENABLED",
                if enabled { "true" } else { "false" },
            ),
        ]),
        None => private_price_cache(),
    };
    let Some(cache) = cache else {
        return;
    };
    let first = json!({
        "type":"response.create","model":MODEL,"event_id":"first","max_output_tokens":8,
        "input":"one","prompt_cache_key":"fixture-prompt","reasoning":{"effort":"none"},"reasoning_effort":"none"
    });
    std::fs::write(
        cache.join("model_pricing.json"),
        json!({(MODEL):{"input_cost_per_token":0.000001,"output_cost_per_token":0.000002}})
            .to_string(),
    )
    .unwrap();
    let threshold = first.to_string().len();
    let automatic = mode == "ctx_pool";
    let switches = if automatic { 1 } else { 10 };
    let config = format!(
        "pricing: {{}}\ngateway:\n  max_account_switches: {switches}\n  openai_ws:\n    mode_router_v2_enabled: true\n    http_bridge_enabled: {automatic}\n    http_bridge_threshold_bytes: {threshold}\n"
    );
    std::fs::write(cache.join("config.yaml"), config).unwrap();
    let (dir, _, db) = fixture().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    struct SeenAttempt {
        event: String,
        receipt: String,
        account: String,
        created_us: i64,
    }
    #[derive(Clone)]
    struct BridgeProbe {
        reject_in_stream: bool,
        db: sqlx::SqlitePool,
        attempts: std::sync::Arc<std::sync::Mutex<Vec<SeenAttempt>>>,
    }
    let probe = BridgeProbe {
        reject_in_stream: automatic,
        db: db.clone(),
        attempts: Default::default(),
    };
    async fn bridge_provider(
        axum::extract::State(probe): axum::extract::State<BridgeProbe>,
        headers: axum::http::HeaderMap,
        axum::Json(q): axum::Json<Value>,
    ) -> axum::response::Response {
        use axum::response::IntoResponse;

        let label = q["event_id"].as_str().unwrap_or("warmup");
        let state = headers
            .get("x-codex-turn-state")
            .map(|v| v.to_str().unwrap());
        let expected = match label {
            "warmup" | "after_warmup" | "context_prewarm" | "context_continued" => {
                Some("fixture-heat")
            }
            "cipher_rejected" | "cipher_filtered" | "cipher_isolated" => None,
            "first" => Some("fixture-start"),
            "second" | "reject" | "reconnect" | "replay" => Some("fixture-next"),
            "background" | "other_key" | "rotated" | "early_end" | "retry_http" | "retry_sse"
            | "retry_failed" | "exhaust" | "later_failure" | "metered_error" => None,
            _ => panic!("unexpected request"),
        };
        if !matches!(
            label,
            "retry_http" | "retry_sse" | "retry_failed" | "exhaust"
        ) {
            assert_eq!(state, expected);
        }
        let token = if matches!(label, "rotated" | "early_end") {
            "Bearer synthetic-replacement"
        } else {
            "Bearer synthetic-bridge"
        };
        if matches!(
            label,
            "retry_http"
                | "retry_sse"
                | "retry_failed"
                | "exhaust"
                | "later_failure"
                | "metered_error"
        ) {
            assert!(matches!(
                headers["authorization"].to_str().unwrap(),
                "Bearer synthetic-replacement" | "Bearer synthetic-spare"
            ));
            let (id, account, created): (String, String, i64) = sqlx::query_as(
                "SELECT id,account_id,created_us FROM message_calls WHERE state='sending' ORDER BY created_us DESC LIMIT 1")
                .fetch_one(&probe.db).await.unwrap();
            let mut attempts = probe.attempts.lock().unwrap();
            let first = !attempts.iter().any(|attempt| attempt.event == label);
            if !matches!(label, "later_failure" | "metered_error") {
                assert_eq!(state, first.then_some("fixture-first-account"));
            }
            attempts.push(SeenAttempt {
                event: label.into(),
                receipt: id,
                account,
                created_us: created,
            });
            if label == "metered_error" {
                return (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(json!({
                        "error":{"code":"server_is_overloaded"},"usage":{"input_tokens":1}
                    })),
                )
                    .into_response();
            }
            if first && matches!(label, "retry_sse" | "retry_failed") {
                let created = json!({"type":"response.created","response":{"id":"resp_abandoned","status":"in_progress"}});
                let detail = json!({"code":"server_is_overloaded","status":503});
                let error = if label == "retry_sse" {
                    json!({"type":"error","response_id":"resp_abandoned","error":detail})
                } else {
                    json!({"type":"response.failed","response":{"id":"resp_abandoned","status":"failed","usage":{"input_tokens":0,"output_tokens":0},"error":detail}})
                };
                return (
                    [("content-type", "text/event-stream")],
                    format!("data: {created}\n\ndata: {error}\n\n"),
                )
                    .into_response();
            }
            if first && label == "retry_http" || matches!(label, "exhaust" | "later_failure") {
                return (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(json!({"error":{"code":"server_is_overloaded"}})),
                )
                    .into_response();
            }
        } else {
            assert_eq!(headers["authorization"], token);
        }
        assert!(headers.get("cookie").is_none());
        assert_eq!(q["stream"], true);
        for field in ["type", "previous_response_id", "generate"] {
            assert!(q.get(field).is_none());
        }
        let id = match label {
            "warmup" => {
                let pending: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM message_calls WHERE state='sending'")
                        .fetch_one(&probe.db)
                        .await
                        .unwrap();
                assert_eq!(pending, 1);
                match q.get("input") {
                    None => {
                        assert!(q.get("store").is_none());
                        "resp_warmup_first"
                    }
                    Some(input) => {
                        assert_eq!(input, &json!([]));
                        assert_eq!(q["store"], false);
                        "resp_warmup_second"
                    }
                }
            }
            "context_prewarm" => {
                assert_eq!(headers["x-codex-beta-features"], "remote_compaction_v2");
                assert_eq!(q["stream_options"], json!({"include_usage":true}));
                assert_eq!(
                    q["input"],
                    json!([{"type":"input_text","text":"fixture context"},{"type":"compaction_trigger"}])
                );
                "resp_context_prewarm"
            }
            "context_continued" => {
                assert!(q.get("stream_options").is_none());
                assert_eq!(
                    q["input"],
                    json!([{"type":"input_text","text":"fixture context"},{"type":"compaction_trigger"}])
                );
                "resp_context_continued"
            }
            "after_warmup" => {
                assert_eq!(q["input"], json!(["resume"]));
                "resp_after_warmup"
            }
            "first" => {
                assert_eq!(q["input"], "one");
                assert_eq!(q["prompt_cache_key"], "fixture-prompt");
                assert!(q.get("reasoning").is_none());
                assert!(q.get("reasoning_effort").is_none());
                "resp_first"
            }
            "second" => {
                assert_eq!(q["input"], json!(["one", "two"]));
                assert_eq!(q["tools"][0]["type"], "function");
                assert_eq!(q["tools"][0]["parameters"]["required"], json!(["input"]));
                assert_eq!(q["tools"][1]["name"], "docs__lookup");
                assert_eq!(
                    q["tool_choice"],
                    json!({"type":"function","name":"write_note"})
                );
                "resp_second"
            }
            "retry_http" => "resp_retry_http",
            "retry_sse" => "resp_retry_sse",
            "retry_failed" => "resp_retry_failed",
            "early_end" => {
                let created = json!({"type":"response.created","response":{"id":"resp_unfinished","status":"in_progress"}});
                return (
                    [("content-type", "text/event-stream")],
                    format!("data: {created}\n\ndata: [DONE]\n\n"),
                )
                    .into_response();
            }
            "replay" => {
                assert_eq!(
                    q["input"],
                    json!({"role":"user","content":"supplied history"})
                );
                "resp_replayed"
            }
            "reject" => {
                let history = q["input"].as_array().unwrap();
                assert_eq!(history.len(), 5);
                assert_eq!(history[2]["type"], "function_call");
                assert_eq!(history[2]["id"], "fc_note");
                assert_eq!(history[2]["arguments"], r#"{"input":"note"}"#);
                assert_eq!(history[3]["name"], "docs__lookup");
                assert_eq!(
                    history[4],
                    json!({"type":"function_call_output","call_id":"call_note","output":"saved"})
                );
                return (axum::http::StatusCode::BAD_REQUEST, "fixture rejection").into_response();
            }
            "cipher_rejected" | "cipher_filtered" | "cipher_isolated" => {
                let items = q["input"].as_array().unwrap();
                if label == "cipher_filtered" {
                    assert_eq!(items.len(), 3);
                    assert_eq!(items[0], json!({"type":"reasoning","summary":[]}));
                    assert_eq!(items[2]["encrypted_content"], "synthetic-new-seal");
                } else {
                    assert_eq!(items.len(), 3);
                    assert_eq!(items[0]["encrypted_content"], "synthetic-stale-seal");
                    assert_eq!(items[2]["type"], "compaction");
                }
                if label == "cipher_rejected" && probe.reject_in_stream {
                    let event =
                        json!({"type":"error","error":{"code":"invalid_encrypted_content"}});
                    return (
                        [("content-type", "text/event-stream")],
                        format!("data: {event}\n\n"),
                    )
                        .into_response();
                }
                let code = if label == "cipher_rejected" {
                    "invalid_encrypted_content"
                } else {
                    "invalid_request"
                };
                return (
                    axum::http::StatusCode::BAD_REQUEST,
                    axum::Json(json!({"error":{"code":code}})),
                )
                    .into_response();
            }
            "reconnect" | "background" | "other_key" | "rotated" => {
                return (axum::http::StatusCode::BAD_REQUEST, "fixture rejection").into_response();
            }
            _ => panic!("unexpected request"),
        };
        let mut prelude = String::new();
        if matches!(label, "first" | "second") {
            let mut created =
                json!({"type":"response.created","response":{"id":id,"status":"in_progress"}});
            if label == "second" {
                created["response"]["created_at"] = 1_700_000_000.into();
            }
            prelude = format!("data: {created}\r\n\r\n");
        }
        let mut event = json!({
            "type": "response.completed",
            "response": {"id":id, "model":MODEL, "status":"completed","created_at":null,"usage":{"input_tokens":10,"output_tokens":2}}
        });
        if label == "context_continued" {
            event["response"]["output"] = json!([{"type":"compaction","id":"cmp_fixture","summary":[{"type":"summary_text","text":"fixture summary"}],"encrypted_content":"synthetic-seal","private_fixture":123}]);
        }
        if label == "second" {
            let mut note = json!({"type":"function_call","name":"write_note","id":"fc_note","call_id":"call_note","arguments":""});
            let added = json!({"type":"response.output_item.added","output_index":0,"item":note});
            note["arguments"] = r#"{"input":"note"}"#.into();
            let calls = [
                added,
                json!({"type":"response.function_call_arguments.delta","item_id":"fc_note","delta":r#"{"input":"no"#}),
                json!({"type":"response.function_call_arguments.delta","call_id":"call_note","name":"write_note","delta":r#"te"}"#}),
                json!({"type":"response.function_call_arguments.done","output_index":0,"arguments":""}),
                json!({"type":"response.output_item.done","output_index":0,"item":note}),
            ];
            for (index, mut call) in calls.into_iter().enumerate() {
                call["sequence_number"] = (index + 1).into();
                prelude.push_str(&format!("data: {call}\r\n\r\n"));
            }
            event["response"]["output"] = json!([note,{"type":"function_call","name":"docs__lookup","id":"fc_lookup","call_id":"call_lookup","arguments":"{}"}]);
            event["sequence_number"] = 6.into();
        }
        let mut response = (
            [("content-type", "text/event-stream")],
            format!(": ping\r\n\r\n{prelude}data: [DONE]\r\n\r\ndata: {event}\r\n\r\n"),
        )
            .into_response();
        if label == "first" {
            response
                .headers_mut()
                .insert("x-codex-turn-state", "fixture-next".parse().unwrap());
        }
        response
    }
    let native_attempts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observed = native_attempts.clone();
    let provider = Router::new()
        .route(
            "/v1/responses",
            axum::routing::post(bridge_provider).get(move || async move {
                observed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                axum::http::StatusCode::NO_CONTENT
            }),
        )
        .with_state(probe.clone());
    let mock = tokio::spawn(async move { axum::serve(listener, provider).await.unwrap() });
    let store = easyapi::Store::open(&dir.path().join("app.sqlite"))
        .await
        .unwrap()
        .with_legacy_gemini_config()
        .unwrap();
    store.initialize_model_prices().await;
    let app = easyapi::router_with_transports(
        store,
        chrono_tz::UTC,
        None,
        "0.000001",
        false,
        easyapi::OpenAiWsConfig::new(true, 1, Some(&origin))
            .unwrap()
            .with_paid_text(true),
    )
    .unwrap();
    // This fixture has native usage only. Create the same installation
    // provenance that a fresh service would set before these users existed.
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1)")
        .execute(&db)
        .await
        .unwrap();
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    sqlx::raw_sql("UPDATE groups SET platform='openai'; UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'").execute(&db).await.unwrap();
    let (_, added) = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"proxies":[],"accounts":[{
            "platform":"openai","name":"bridge","type":"apikey","concurrency":1,
            "extra":{"openai_apikey_responses_websockets_v2_mode":mode},
            "credentials":{"base_url":origin,"api_key":"synthetic-bridge"}
        }]}})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(added["data"]["account_created"], 1);
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,? FROM upstream_accounts").bind(GROUP).execute(&db).await.unwrap();
    let (_, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"bridge","group_id":GROUP})),
        user["access_token"].as_str(),
    )
    .await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/v1/responses", listener.local_addr().unwrap());
    let gateway = tokio::spawn(
        axum::serve(
            listener,
            app.clone()
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .into_future(),
    );
    let secret = key["data"]["key"].as_str().unwrap();
    if let Some(windows) = simple_windows {
        let billing = uuid::Uuid::now_v7().to_string();
        sqlx::query(
            "INSERT INTO groups(id,name,platform,rate_units,config,admin_config)
            SELECT ?,'WS billing','openai',5000,config,admin_config FROM groups WHERE id=?",
        )
        .bind(&billing)
        .bind(GROUP)
        .execute(&db)
        .await
        .unwrap();
        let (_, limited) = api(
            &app,
            "POST",
            "keys",
            Some(json!({"name":"WS windows","group_id":GROUP,"quota":1,"rate_limit_5h":1})),
            user["access_token"].as_str(),
        )
        .await;
        let key_id = limited["data"]["id"].as_str().unwrap();
        sqlx::query("UPDATE personal_keys SET ordered_groups=? WHERE id=?")
            .bind(json!([GROUP, billing]).to_string())
            .bind(key_id)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("UPDATE wallet_balances SET recharge_balance='0.00000000',bonus_balance='0.00000000' WHERE user_id='b'")
            .execute(&db).await.unwrap();
        let mut client = socket_with_headers(
            &url,
            limited["data"]["key"].as_str().unwrap(),
            &[("x-codex-turn-state", "fixture-heat")],
        )
        .await;
        client
            .send(Message::text(
                json!({"type":"response.create","model":MODEL,"generate":false}).to_string(),
            ))
            .await
            .unwrap();
        assert_eq!(
            data(&mut client).await["response"]["id"],
            "resp_warmup_first"
        );
        let (group,rate,enabled,cost,used,bindings): (String,i64,bool,String,String,i64) = sqlx::query_as(
            "SELECT m.group_id,m.rate_e8,m.meter_windows,m.actual_cost,k.usage_5h,
             (SELECT count(*) FROM openai_search_sessions s WHERE s.group_id=m.group_id AND s.account_id=m.account_id)
             FROM message_calls m JOIN personal_keys k ON k.id=m.key_id
             WHERE k.id=? AND m.ws_simple=1 AND m.responses_ws_bridge=1 AND m.state='settled'"
        ).bind(key_id).fetch_one(&db).await.unwrap();
        assert_eq!(
            (group.as_str(), rate, enabled, bindings),
            (billing.as_str(), 50_000_000, windows, 1)
        );
        let cost = easyapi::usage_cost_e10(&cost).unwrap();
        assert!(cost > 0);
        assert_eq!(
            easyapi::usage_cost_e10(&used),
            Some(if windows { cost } else { 0 })
        );
        sqlx::query("UPDATE personal_keys SET usage_5h='1.00000000',window_5h_us=unixepoch()*1000000 WHERE id=?")
            .bind(key_id).execute(&db).await.unwrap();
        // A cheaper group becomes available after connection. The second turn still belongs to the first group.
        sqlx::query("UPDATE groups SET rate_units=2500 WHERE id=?")
            .bind(GROUP)
            .execute(&db)
            .await
            .unwrap();
        if !windows {
            sqlx::query("CREATE TRIGGER interrupt_ws BEFORE INSERT ON usage_cost_events BEGIN SELECT RAISE(ABORT,'fixture'); END")
                .execute(&db).await.unwrap();
        }
        let next = json!({"event_id":"after_warmup","input":"resume","previous_response_id":"resp_warmup_first","max_output_tokens":8});
        client.send(Message::text(next.to_string())).await.unwrap();
        if windows {
            let frame = timeout(Duration::from_secs(3), client.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert!(
                matches!(frame,Message::Close(Some(end)) if u16::from(end.code)==1008 && end.reason=="billing check failed")
            );
        } else {
            assert_eq!(data(&mut client).await["status"], 500);
            let pending: (String, i64) = sqlx::query_as(
                "SELECT m.group_id,
                (SELECT count(*) FROM pending_wallet_estimates WHERE user_id='b')
                FROM message_calls m WHERE ws_simple=1 AND state='metered'",
            )
            .fetch_one(&db)
            .await
            .unwrap();
            assert_eq!(pending, (billing.clone(), 0));
            sqlx::query("DROP TRIGGER interrupt_ws")
                .execute(&db)
                .await
                .unwrap();
            let reopened = easyapi::Store::open(&dir.path().join("app.sqlite"))
                .await
                .unwrap();
            for _ in 0..2 {
                easyapi::recover_message_charges(&reopened).await.unwrap();
            }
        }
        let totals:(i64,i64,i64,String,String,String)=sqlx::query_as("SELECT
            (SELECT count(*) FROM message_calls WHERE group_id=? AND ws_simple=1 AND state='settled'),
            (SELECT count(*) FROM usage_cost_events),(SELECT count(*) FROM wallet_usage_debits),
            k.quota_used,k.usage_5h,w.recharge_balance FROM personal_keys k JOIN wallet_balances w ON k.user_id=w.user_id WHERE k.id=?")
            .bind(billing).bind(key_id).fetch_one(&db).await.unwrap();
        let turns = if windows { 1 } else { 2 };
        assert_eq!((totals.0, totals.1, totals.2), (turns, turns, 0));
        assert_eq!(easyapi::usage_cost_e10(&totals.3), Some(0));
        assert_eq!(easyapi::usage_cost_e10(&totals.4), Some(10_000_000_000));
        assert_eq!(easyapi::usage_cost_e10(&totals.5), Some(0));
        gateway.abort();
        mock.abort();
        return;
    }
    if automatic {
        let mut below_threshold = first.clone();
        below_threshold["input"] = json!("on");
        assert_eq!(below_threshold.to_string().len() + 1, threshold);
        let mut probe = socket(&url, secret).await;
        probe
            .send(Message::text(below_threshold.to_string()))
            .await
            .unwrap();
        assert_eq!(data(&mut probe).await["status"], 502);
        assert_eq!(
            native_attempts.load(std::sync::atomic::Ordering::Relaxed),
            1
        );
    }
    let mut warming = socket_with_headers(
        &url,
        secret,
        &[
            ("x-codex-turn-state", "fixture-heat"),
            ("x-codex-beta-features", "remote_compaction_v2"),
        ],
    )
    .await;
    // Interior JSON whitespace counts toward the automatic bridge threshold.
    let first_warmup = format!(
        r#"{{"type":"response.create","model":"{MODEL}",{}"generate":false}}"#,
        " ".repeat(threshold)
    );
    warming.send(Message::text(first_warmup)).await.unwrap();
    let terminal = data(&mut warming).await;
    assert_eq!(terminal["response"]["id"], "resp_warmup_first");
    assert_eq!(terminal["response"]["usage"]["output_tokens"], 2);
    let resume = json!({"event_id":"after_warmup","input":"resume","previous_response_id":"resp_warmup_first","max_output_tokens":8});
    warming
        .send(Message::text(resume.to_string()))
        .await
        .unwrap();
    assert_eq!(
        data(&mut warming).await["response"]["id"],
        "resp_after_warmup"
    );
    let warmup = json!({"generate":false,"input":[],"store":false});
    warming
        .send(Message::text(warmup.to_string()))
        .await
        .unwrap();
    assert_eq!(
        data(&mut warming).await["response"]["id"],
        "resp_warmup_second"
    );
    let context = json!({"type":"input_text","text":"fixture context"});
    let prewarm = json!({"event_id":"context_prewarm","generate":false,"input":[context,{"type":"compaction_trigger"}],"stream_options":{"include_usage":true}});
    warming
        .send(Message::text(prewarm.to_string()))
        .await
        .unwrap();
    let done = data(&mut warming).await;
    assert_eq!(done["response"]["id"], "resp_context_prewarm");
    assert_eq!(done["response"]["usage"]["input_tokens"], 10);
    let mut next =
        json!({"event_id":"context_continued","previous_response_id":"resp_context_prewarm"});
    if automatic {
        next["input"] = json!([]);
    }
    warming.send(Message::text(next.to_string())).await.unwrap();
    let terminal = data(&mut warming).await;
    assert_eq!(terminal["response"]["id"], "resp_context_continued");
    assert_eq!(
        terminal["response"]["output"][0],
        json!({"type":"compaction","id":"cmp_fixture","summary":[{"type":"summary_text","text":"fixture summary"}],"encrypted_content":"synthetic-seal"})
    );
    warming.close(None).await.unwrap();
    let mut client = socket_with_headers(
        &url,
        secret,
        &[
            ("session-id", "fixture-session"),
            ("thread-id", "fixture-thread"),
            ("x-codex-turn-state", "fixture-start"),
        ],
    )
    .await;
    for (label, input, previous) in [
        ("first", "one", None),
        ("second", "two", Some("resp_first")),
        ("reject", "three", None),
    ] {
        let mut turn = json!({"type":"response.create","model":MODEL,"event_id":label,"max_output_tokens":8,"input":input});
        if label == "first" {
            turn = first.clone();
        }
        if label == "second" && !automatic {
            turn["input"] = json!(["one", "two"]);
        }
        if matches!(label, "second" | "reject") {
            turn["tools"] = json!([{"type":"custom","name":"write_note"},{"type":"namespace","name":"docs","tools":[{"type":"function","name":"lookup"}]}]);
            turn["tool_choice"] = json!({"type":"custom","name":"write_note"});
        }
        if label == "reject" {
            turn["previous_response_id"] = "resp_second".into();
            turn["input"] =
                json!([{"type":"custom_tool_call_output","call_id":"call_note","output":"saved"}]);
        }
        if let Some(id) = previous {
            turn["previous_response_id"] = json!(id);
        }
        client.send(Message::text(turn.to_string())).await.unwrap();
        let reply = data(&mut client).await;
        if label == "reject" {
            assert_eq!(reply["status"], 400);
        } else {
            assert_eq!(reply["type"], "response.created");
            let started = reply["response"]["created_at"].as_i64().unwrap();
            assert!(started > 0);
            if label == "second" {
                assert_eq!(started, 1_700_000_000);
                let item = data(&mut client).await;
                assert_eq!(item["item"]["id"], "ctc_note");
                assert_eq!(item["item"]["type"], "custom_tool_call");
                let delta = data(&mut client).await;
                assert_eq!(delta["type"], "response.custom_tool_call_input.delta");
                assert_eq!(delta["delta"], "note");
                let done = data(&mut client).await;
                assert_eq!(done["type"], "response.custom_tool_call_input.done");
                assert_eq!(done["item_id"], "ctc_note");
                assert_eq!(done["input"], "note");
                assert_eq!(done["sequence_number"], 3);
                let item = data(&mut client).await;
                assert_eq!(item["item"]["input"], "note");
            }
            let terminal = data(&mut client).await;
            assert_eq!(terminal["type"], "response.completed");
            assert_eq!(terminal["response"]["id"], format!("resp_{label}"));
            if label == "second" {
                assert_eq!(terminal["sequence_number"], 5);
                let calls = &terminal["response"]["output"];
                assert_eq!(calls[0]["type"], "custom_tool_call");
                assert_eq!(calls[1]["namespace"], "docs");
                assert_eq!(calls[1]["name"], "lookup");
            }
            assert_eq!(terminal["response"]["created_at"], started);
        }
    }
    let mut conflicting = socket(&url, secret).await;
    let mut request = first.clone();
    request["event_id"] = "conflicting_tools".into();
    request["tools"] =
        json!([{"type":"function","name":"duplicate"},{"type":"custom","name":"duplicate"}]);
    conflicting
        .send(Message::text(request.to_string()))
        .await
        .unwrap();
    let error = data(&mut conflicting).await;
    assert_eq!(error["status"], 400);
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("conflicts")
    );
    let mut resumed = socket_with_headers(
        &url,
        secret,
        &[
            ("thread-id", "fixture-thread"),
            ("session-id", "fixture-session"),
        ],
    )
    .await;
    let mut replay = first.clone();
    replay["event_id"] = "replay".into();
    replay["previous_response_id"] = "resp_second".into();
    replay["input"] = json!({"role":"user","content":"supplied history"});
    resumed
        .send(Message::text(replay.to_string()))
        .await
        .unwrap();
    assert_eq!(data(&mut resumed).await["response"]["id"], "resp_replayed");
    resumed.close(None).await.unwrap();
    if automatic {
        assert_eq!(
            native_attempts.load(std::sync::atomic::Ordering::Relaxed),
            1
        );
    }
    for input in [
        json!([{"type":"item_reference","id":"msg_prior"}]),
        json!([{"type":"function_call","call_id":"call_local","name":"note","arguments":"{}"},
            {"type":"function_call_output","call_id":"call_local","output":"ok"},
            {"type":"function_call_output","call_id":"call_other","output":"unknown"}]),
    ] {
        let mut reference = socket(&url, secret).await;
        replay["input"] = input;
        reference
            .send(Message::text(replay.to_string()))
            .await
            .unwrap();
        let Some(Ok(Message::Close(Some(close)))) =
            timeout(Duration::from_secs(3), reference.next())
                .await
                .unwrap()
        else {
            panic!("unbound tool context must close");
        };
        assert_eq!(u16::from(close.code), 1008);
    }
    let (status, other) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"name":"another-bridge-key","group_id":GROUP})),
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    for label in ["cipher_rejected", "cipher_filtered", "cipher_isolated"] {
        let caller = if label == "cipher_isolated" {
            other["data"]["key"].as_str().unwrap()
        } else {
            secret
        };
        let mut socket =
            socket_with_headers(&url, caller, &[("session-id", "fixture-cipher-session")]).await;
        let mut rows = vec![
            json!({"type":"reasoning","encrypted_content":"synthetic-stale-seal","summary":[]}),
            json!({"role":"user","content":"preserve"}),
            json!({"type":"compaction","encrypted_content":"synthetic-compaction"}),
        ];
        if label == "cipher_filtered" {
            rows.push(
                json!({"type":"reasoning","encrypted_content":"synthetic-new-seal","summary":[]}),
            );
        }
        let mut request = first.clone();
        request["event_id"] = label.into();
        request["input"] = Value::Array(rows);
        socket
            .send(Message::text(request.to_string()))
            .await
            .unwrap();
        assert_eq!(data(&mut socket).await["status"], 400);
    }
    for label in ["reconnect", "background", "other_key", "rotated"] {
        let mut headers = vec![
            ("session-id", "fixture-session"),
            ("thread-id", "fixture-thread"),
        ];
        if label == "background" {
            headers.push(("x-codex-turn-metadata", r#"{"request_kind":"memory"}"#));
        }
        if label == "rotated" {
            let id: String =
                sqlx::query_scalar("SELECT id FROM upstream_accounts WHERE name='bridge'")
                    .fetch_one(&db)
                    .await
                    .unwrap();
            let (status, _) = api(
                &app,
                "PUT",
                &format!("admin/accounts/{id}"),
                Some(json!({"credentials":{"api_key":"synthetic-replacement","base_url":origin}})),
                admin["access_token"].as_str(),
            )
            .await;
            assert_eq!(status, 200);
            headers.push(("x-codex-turn-state", "fixture-next"));
        }
        let caller = if label == "other_key" {
            other["data"]["key"].as_str().unwrap()
        } else {
            secret
        };
        let mut next = socket_with_headers(&url, caller, &headers).await;
        let mut request = first.clone();
        request["event_id"] = label.into();
        // Each probe is a fresh connection. Keep its first frame above the automatic threshold.
        request["instructions"] = "reconnect fixture".into();
        next.send(Message::text(request.to_string())).await.unwrap();
        assert_eq!(data(&mut next).await["status"], 400);
    }
    let rows: (i64, i64) =
        sqlx::query_as("SELECT count(*),sum(state='settled') FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap();
    let settled = 8;
    assert_eq!(rows, (settled, settled));
    let recorded: (i64, i64) = sqlx::query_as(
        "SELECT count(*),sum(compaction) FROM visible_native_usage_history
         WHERE kind='ws_v2' AND raw_kind=3 AND responses_http_stream=1 AND responses_ws_bridge=1",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(recorded, (settled, 2));
    let (status, history) = api(
        &app,
        "GET",
        "usage?request_type=ws_v2&native_compaction_v2=true",
        None,
        user["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    let items = history["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|row| row["openai_ws_mode"] == true && row["native_compaction_v2"] == true)
    );
    let mut interrupted = socket(&url, secret).await;
    let mut request = first.clone();
    request["event_id"] = "early_end".into();
    interrupted
        .send(Message::text(request.to_string()))
        .await
        .unwrap();
    let failure = data(&mut interrupted).await;
    assert_eq!(failure["type"], "error");
    assert_eq!(failure["status"], 502);
    let charged: i64 =
        sqlx::query_scalar("SELECT count(*) FROM message_calls WHERE state='settled'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(charged, settled);
    // The ambiguous EOF keeps its original slot. Reserve a second slot for
    // failover without removing the unsettled receipt or releasing its estimate.
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM native_dispatch_occupancy WHERE user_id='b'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        1
    );
    sqlx::query("UPDATE upstream_account_data SET concurrency=2 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='bridge')").execute(&db).await.unwrap();
    let (_, spare) = api(
        &app,
        "POST",
        "admin/accounts/data",
        Some(json!({"data":{"proxies":[],"accounts":[{
            "platform":"openai","name":"spare","type":"apikey","concurrency":1,
            "extra":{"openai_apikey_responses_websockets_v2_mode":mode},
            "credentials":{"base_url":origin,"api_key":"synthetic-spare"}
        }]}})),
        admin["access_token"].as_str(),
    )
    .await;
    assert_eq!(spare["data"]["account_created"], 1);
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,? FROM upstream_accounts WHERE name='spare'").bind(GROUP).execute(&db).await.unwrap();
    for label in ["retry_http", "retry_sse", "retry_failed", "exhaust"] {
        let mut client = socket_with_headers(
            &url,
            secret,
            &[("x-codex-turn-state", "fixture-first-account")],
        )
        .await;
        let mut frame = first.clone();
        frame["event_id"] = label.into();
        frame["instructions"] = "failover fixture".into();
        client.send(Message::text(frame.to_string())).await.unwrap();
        if label == "exhaust" {
            let Some(Ok(Message::Close(Some(close)))) =
                timeout(Duration::from_secs(3), client.next())
                    .await
                    .unwrap()
            else {
                panic!("expected exhausted failover");
            };
            assert_eq!(u16::from(close.code), 1013);
        } else {
            let done = data(&mut client).await;
            assert_eq!(
                done["type"],
                "response.completed",
                "{label} status={} code={} attempts={}",
                done["status"],
                done["error"]["code"],
                probe.attempts.lock().unwrap().len()
            );
            assert_eq!(done["response"]["id"], format!("resp_{label}"));
            if label == "retry_http" {
                frame["event_id"] = "later_failure".into();
                client.send(Message::text(frame.to_string())).await.unwrap();
                assert_eq!(data(&mut client).await["status"], 503);
            }
        }
        let attempts = probe.attempts.lock().unwrap();
        let rows: Vec<_> = attempts
            .iter()
            .filter(|attempt| attempt.event == label)
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].receipt, rows[1].receipt);
        assert_ne!(rows[0].account, rows[1].account);
        assert_eq!(rows[0].created_us, rows[1].created_us);
    }
    assert_eq!(
        probe
            .attempts
            .lock()
            .unwrap()
            .iter()
            .filter(|attempt| attempt.event == "later_failure")
            .count(),
        1
    );
    let mut ambiguous = socket(&url, secret).await;
    let mut metered = first.clone();
    metered["event_id"] = "metered_error".into();
    ambiguous
        .send(Message::text(metered.to_string()))
        .await
        .unwrap();
    assert_eq!(data(&mut ambiguous).await["status"], 503);
    assert_eq!(
        probe
            .attempts
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.event == "metered_error")
            .count(),
        1
    );
    let final_counts: (i64, i64) =
        sqlx::query_as("SELECT count(*),sum(state='settled') FROM message_calls")
            .fetch_one(&db)
            .await
            .unwrap();
    // The early EOF and the 503 carrying usage retain their original reservations.
    assert_eq!(final_counts, (settled + 5, settled + 3));
    let debited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM message_calls m
        JOIN wallet_usage_debits d ON d.key_id=m.key_id AND d.request_tag=m.request_tag
        WHERE m.state='settled' AND m.user_id='b'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(debited, settled + 3);
    gateway.abort();
    mock.abort();
}
