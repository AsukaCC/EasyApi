use super::{api, fixture, login};
use serde_json::{Value, json};

const SNAP: &str = "admin/dashboard/snapshot-v2";
const RANGE: &str = "start_date=2026-03-08&end_date=2026-03-08&timezone=America%2FNew_York";

#[tokio::test]
async fn chart_routes_keep_auth_filters_raw_model_and_role_scope() {
    let (_dir, app, db) = fixture().await;
    let a = login(&app, "a").await;
    let b = login(&app, "b").await;
    let token = a["access_token"].as_str();
    for base in ["admin/dashboard", "admin/accounts/admin-usage"] {
        for k in [
            "trend",
            "models",
            "groups",
            if base.ends_with("dashboard") {
                "snapshot-v2"
            } else {
                "snapshot"
            },
        ] {
            let p = format!("{base}/{k}?include_stats=false");
            assert_eq!(api(&app, "GET", &p, None, None).await.0, 401);
            assert_eq!(
                api(&app, "GET", &p, None, b["access_token"].as_str())
                    .await
                    .0,
                403
            );
            assert_eq!(api(&app, "GET", &p, None, token).await.0, 503);
        }
    }
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('p','p','anthropic','apikey'); INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) SELECT id,id,'fixture','{}','then','then','then' FROM users; INSERT INTO groups(id,name) VALUES('g','group');").execute(&db).await.unwrap();
    // March 8 starts at 05:00 UTC; dashboard's explicit end is exactly 24 hours later, even over DST.
    for (i, (time, owner, group, raw, requested, response)) in [
        ("2026-03-08T04:59:59Z", "b", None, "x", "before", "x"),
        (
            "2026-03-08T05:00:00Z",
            "a",
            Some("g"),
            "sent",
            "alias",
            "different",
        ),
        ("2026-03-08T06:10:00Z", "b", None, "r2", "alias", "r2"),
        ("2026-03-09T04:59:59Z", "b", None, "r2", "alias", "r2"),
        ("2026-03-09T05:00:00Z", "b", None, "x", "after", "x"),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,group_id,account_id,request_tag,payload_tag,explicit_id,model,requested_model,response_model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) VALUES(?,?,?,?,'p',randomblob(32),zeroblob(32),1,?,?,?,100000000,2500,1,0,'UTC','0',1,'settled',unixepoch(?)*1000000,1,2,'0.00006100','0.00001001')").bind(i.to_string()).bind(owner).bind(owner).bind(group).bind(raw).bind(requested).bind(response).bind(time).execute(&db).await.unwrap();
    }
    let start: i64 = sqlx::query_scalar("SELECT unixepoch('2026-03-08T00:00:00Z')*1000000")
        .fetch_one(&db)
        .await
        .unwrap();
    super::dashboard_users::aggregate_fixture(&_dir, &db, start, start + 2 * 86_400_000_000).await;
    let get = async |p: String| {
        let (s, v) = api(&app, "GET", &p, None, token).await;
        assert_eq!(s, 200, "{p}: {v}");
        v["data"].clone()
    };
    let flags = "include_stats=no&include_group_stats=on&granularity=hour";
    let s = get(format!("{SNAP}?{RANGE}&{flags}&scope=all&model=sent")).await;
    assert_eq!(s["end_date"], "2026-03-08");
    assert_eq!(s["trend"][0]["requests"], 1);
    assert_eq!(s["trend"].as_array().unwrap().len(), 1);
    assert_eq!(s["models"][0]["model"], "alias");
    assert_eq!(s["models"][0]["requests"], 3);
    assert_eq!(s["models"][0]["account_cost"].as_f64(), Some(0.00004575));
    assert_eq!(s["groups"][0]["group_id"], "");
    assert_eq!(s["groups"][1]["group_name"], "group");
    assert_eq!(s["groups"][0]["requests"], 2);
    let hourly = get(format!(
        "admin/dashboard/trend?{RANGE}&scope=all&granularity=hour"
    ))
    .await;
    let points = hourly["trend"].as_array().unwrap();
    assert_eq!(
        points
            .iter()
            .map(|p| p["date"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["2026-03-08 13:00", "2026-03-08 14:00", "2026-03-09 12:00"]
    );
    assert!(
        points
            .iter()
            .all(|p| p["requests"] == 1 && p.get("account_cost").is_none())
    );
    let daily = get(format!(
        "{SNAP}?{RANGE}&scope=all&include_stats=0&include_model_stats=0&granularity=invalid"
    ))
    .await;
    assert_eq!(daily["granularity"], "day");
    assert_eq!(daily["trend"][0]["requests"], 2);
    assert_eq!(daily["trend"][1]["requests"], 1);
    assert!(daily.get("models").is_none() && daily.get("groups").is_none());
    assert!(chrono::DateTime::parse_from_rfc3339(daily["generated_at"].as_str().unwrap()).is_ok());
    let m = get(format!(
        "admin/dashboard/models?{RANGE}&model_source=mapping&user_id=bad"
    ))
    .await;
    assert_eq!(m["models"][0]["model"], "alias -> r2");
    assert_eq!(m["models"][0]["requests"], 2);
    let forced=get(format!("admin/accounts/admin-usage/models?{RANGE}&scope=regular&model_source=upstream&upstream_model_mismatch=true")).await;
    assert_eq!(forced["models"][0]["model"], "sent");
    assert_eq!(forced["models"][0]["total_tokens"], 3);
    let empty = get(format!(
        "{SNAP}?{RANGE}&{flags}&scope=regular&upstream_model_mismatch=true"
    ))
    .await;
    for k in ["trend", "groups", "models", "stats", "users_trend"] {
        assert!(empty.get(k).is_none(), "{k}");
    }
    let t = get(format!(
        "admin/dashboard/trend?{RANGE}&scope=all&model=absent"
    ))
    .await;
    assert_eq!(t["trend"], json!([]));
    for path in [
        format!("{SNAP}?user_id=invalid&include_stats=false"),
        "admin/dashboard/models?model_source=bogus".into(),
        "admin/dashboard/trend?granularity=week".into(),
    ] {
        assert_eq!(api(&app, "GET", &path, None, token).await.0, 400);
    }
    let zero = get(format!(
        "admin/accounts/admin-usage/snapshot?{flags}&scope=INVALID&start_date=bad&end_date=bad"
    ))
    .await;
    assert_eq!(zero["granularity"], "hour");
    assert!(zero["start_date"].is_string());
    assert_eq!(s.get("stats"), None::<&Value>);
    // This old account has an identity but no operational data; do not invent its status.
    assert_eq!(api(&app, "GET", SNAP, None, token).await.0, 503);
    sqlx::query("UPDATE upstream_accounts SET deleted_at='then' WHERE id='p'")
        .execute(&db)
        .await
        .unwrap();
    for opts in ["", "include_stats=true&include_users_trend=true"] {
        assert_eq!(
            get(format!("{SNAP}?{opts}")).await["stats"]["total_requests"],
            4
        );
    }
    sqlx::query("UPDATE message_calls SET requested_model=NULL WHERE id='1'")
        .execute(&db)
        .await
        .unwrap();
    for mode in ["requested", "mapping"] {
        let (status, body) = api(
            &app,
            "GET",
            &format!("admin/accounts/admin-usage/models?{RANGE}&model_source={mode}"),
            None,
            token,
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["reason"], "USAGE_HISTORY_INCOMPLETE");
    }
    let known = get(format!(
        "admin/accounts/admin-usage/models?{RANGE}&model_source=upstream"
    ))
    .await;
    assert_eq!(known["models"][0]["model"], "sent");
    let known=get(format!("{SNAP}?{RANGE}&scope=admin&include_stats=false&include_model_stats=false&include_group_stats=true")).await;
    assert_eq!(known["trend"][0]["requests"], 1);
    assert_eq!(known["groups"][0]["group_name"], "group");
    // The invalid model receipt above belongs to an administrator. A regular-scope
    // snapshot still includes the other users' series, including zero-filled hours.
    use axum::{
        body::{Body, to_bytes},
        http::{Request, header},
    };
    use tower::ServiceExt;
    let fetch = async |path: &str, jwt: &str, tag: Option<&str>| {
        let mut request = Request::get(format!("/api/v1/{path}"))
            .header(header::AUTHORIZATION, format!("Bearer {jwt}"));
        if let Some(tag) = tag {
            request = request.header(header::IF_NONE_MATCH, tag);
        }
        app.clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    };
    let path = format!(
        "{SNAP}?{RANGE}&scope=regular&include_stats=false&include_users_trend=true&granularity=hour&model=cache-probe"
    );
    let jwt = token.unwrap();
    let first = fetch(&path, jwt, None).await;
    assert_eq!(first.status(), 200);
    assert_eq!(first.headers()["x-snapshot-cache"], "miss");
    let tag = first.headers()[header::ETAG].to_str().unwrap().to_owned();
    let body = to_bytes(first.into_body(), 1 << 20).await.unwrap();
    let snapshot: Value = serde_json::from_slice(&body).unwrap();
    assert!(snapshot["data"]["users_trend"].as_array().unwrap().len() > 1);
    let repeated = fetch(&path.replace("=false", "=off"), jwt, None).await;
    assert_eq!(repeated.headers()["x-snapshot-cache"], "hit");
    assert_eq!(to_bytes(repeated.into_body(), 1 << 20).await.unwrap(), body);
    let weak = format!("\"older\", W/{tag}");
    let conditional = fetch(&path, jwt, Some(&weak)).await;
    assert_eq!(conditional.status(), 304);
    assert_eq!(conditional.headers()[header::ETAG], tag.as_str());
    assert!(
        conditional
            .headers()
            .get_all(header::VARY)
            .iter()
            .any(|v| v.to_str().unwrap().contains("If-None-Match"))
    );
    assert!(!conditional.headers().contains_key("x-snapshot-cache"));
    assert!(
        to_bytes(conditional.into_body(), 1024)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        fetch(&format!("{path}&users_trend_limit=8"), jwt, Some("*"))
            .await
            .status(),
        304
    );
    let chart = fetch(
        &format!("admin/dashboard/models?{RANGE}&scope=regular"),
        jwt,
        None,
    )
    .await;
    assert_eq!(chart.headers()["x-snapshot-cache"], "hit");
    let user_chart = fetch(
        &format!("admin/dashboard/users-trend?{RANGE}&scope=regular&granularity=hour"),
        jwt,
        None,
    )
    .await;
    assert_eq!(user_chart.headers()["x-snapshot-cache"], "hit");
    assert_eq!(
        fetch(&path, b["access_token"].as_str().unwrap(), Some(&tag))
            .await
            .status(),
        403
    );
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(fetch(&path, jwt, Some(&tag)).await.status(), 401);
}
