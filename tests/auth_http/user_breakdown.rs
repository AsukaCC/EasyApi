use super::{api, fixture, login};
use serde_json::json;

const PATH: &str = "admin/dashboard/user-breakdown";
const DAYS: &str = "start_date=2026-03-08&end_date=2026-03-08&timezone=America%2FNew_York";

#[tokio::test]
async fn breakdown_scopes_models_endpoints_sort_and_incomplete_history() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let user = login(&app, "b").await;
    let jwt = admin["access_token"].as_str();
    let get = async |q: &str| api(&app, "GET", &format!("{PATH}?{DAYS}&{q}"), None, jwt).await;
    assert_eq!(api(&app, "GET", PATH, None, None).await.0, 401);
    assert_eq!(
        api(&app, "GET", PATH, None, user["access_token"].as_str())
            .await
            .0,
        403
    );
    assert_eq!(get("").await.0, 503);
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('p','P','anthropic','apikey'); INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) SELECT id,id,'fixture','{}','then','then','then' FROM users;").execute(&db).await.unwrap();
    for (id, owner, token_in, token_out, base, paid, time) in [
        (
            "1",
            "a",
            12,
            1,
            "0.40000000",
            "0.00000001",
            "2026-03-08T05:00:00Z",
        ),
        (
            "2",
            "a",
            12,
            1,
            "0.40000000",
            "0.00000001",
            "2026-03-09T04:59:59Z",
        ),
        (
            "3",
            "b",
            1,
            9,
            "0.10000000",
            "0.70000000",
            "2026-03-08T12:00:00Z",
        ),
        (
            "4",
            "b",
            1,
            9,
            "0.10000000",
            "0.70000000",
            "2026-03-09T05:00:00Z",
        ),
    ] {
        sqlx::query("INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,requested_model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) VALUES(?,?,?,'p',randomblob(32),zeroblob(32),1,'sent','alias',100000000,2500,1,0,'UTC','0',1,'settled',unixepoch(?)*1000000,?,?,?,?)").bind(id).bind(owner).bind(owner).bind(time).bind(token_in).bind(token_out).bind(base).bind(paid).execute(&db).await.unwrap();
    }
    let data = async |q: &str| {
        let (s, b) = get(q).await;
        assert_eq!(s, 200, "{q}: {b}");
        b["data"].clone()
    };
    let r = data("scope=all").await;
    assert_eq!(r["start_date"], "2026-03-08");
    assert_eq!(r["end_date"], "2026-03-08");
    assert_eq!(r["users"].as_array().unwrap().len(), 2);
    assert_eq!(r["users"][0]["user_id"], "b");
    let a = &r["users"][1];
    assert_eq!(a.as_object().unwrap().len(), 10);
    for (k, v) in [
        ("user_id", json!("a")),
        ("email", json!("a@example.test")),
        ("requests", json!(2)),
        ("input_tokens", json!(24)),
        ("output_tokens", json!(2)),
        ("cache_tokens", json!(0)),
        ("total_tokens", json!(26)),
    ] {
        assert_eq!(a[k], v, "{k}");
    }
    assert_eq!(a["actual_cost"].as_f64(), Some(0.00000002));
    assert_eq!(a["account_cost"].as_f64(), Some(0.2));
    assert_eq!(a["cost"].as_f64(), Some(0.8));
    for (sort, who) in [
        ("requests", "a"),
        ("input_tokens", "a"),
        ("output_tokens", "b"),
        ("total_tokens", "a"),
        ("cost", "a"),
        ("actual_cost", "b"),
        ("account_cost", "b"),
        ("invalid", "b"),
    ] {
        let rows = data(&format!("scope=all&sort_by={sort}&limit=1")).await;
        assert_eq!(rows["users"].as_array().unwrap().len(), 1);
        assert_eq!(rows["users"][0]["user_id"], who);
    }
    for filter in [
        "model=alias",
        "model=sent&model_source=upstream",
        "model=alias%20-%3E%20sent&model_source=mapping",
        "endpoint=%2Fv1%2Fmessages&endpoint_type=odd",
        "endpoint=%2Fv1%2Fmessages&endpoint_type=upstream",
        "endpoint=%2Fv1%2Fmessages%20-%3E%20%2Fv1%2Fmessages&endpoint_type=path",
        "stream=garbage&billing_type=bad&group_id=no&upstream_model_mismatch=bad",
    ] {
        let v = data(filter).await;
        assert_eq!(v["users"].as_array().unwrap().len(), 1, "{filter}");
        assert_eq!(v["users"][0]["user_id"], "b");
    }
    for filter in [
        "scope=all&model=sent",
        "scope=all&request_type=sync&stream=true",
        "endpoint=unknown",
        "scope=all&billing_type=1",
    ] {
        assert_eq!(data(filter).await["users"], json!([]));
    }
    for q in [
        "model_source=",
        "model_source=wrong",
        "scope=bad",
        "billing_mode=bad",
        "native_compaction_v2=bad",
        "request_type=bad",
    ] {
        assert_eq!(get(q).await.0, 400, "{q}");
    }
    sqlx::query("UPDATE message_calls SET requested_model=NULL WHERE id='1'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get("scope=admin&model=alias&limit=1").await.0, 503);
    assert_eq!(
        data("scope=admin&model=alias&endpoint=absent").await["users"],
        json!([])
    );
    assert_eq!(
        data("scope=admin&model_source=upstream&model=sent").await["users"][0]["requests"],
        2
    );
    assert_eq!(data("scope=admin").await["users"][0]["requests"], 2);
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(get("scope=all").await.0, 401);
}

#[tokio::test]
async fn ranking_limit_is_applied_after_aggregation() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1); INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('p','P','anthropic','apikey');
        WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<205) INSERT INTO users(id,email,password_hash,role) SELECT printf('u%03d',x),printf('u%03d@example.test',x),'disabled-fixture','user' FROM n;
        INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) SELECT id,id,'fixture','{}','then','then','then' FROM users WHERE id GLOB 'u*';
        INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,requested_model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) SELECT id,id,id,'p',randomblob(32),zeroblob(32),1,'sent','alias',100000000,10000,1,0,'UTC','0',1,'settled',unixepoch('2026-03-08T12:00:00Z')*1000000,cast(substr(id,2) as integer),0,'0.00000000','0.00000000' FROM personal_keys").execute(&db).await.unwrap();
    for (lim, n) in [
        ("1", 1),
        ("200", 200),
        ("201", 50),
        ("0", 50),
        ("invalid", 50),
        ("", 50),
    ] {
        let (s, r) = api(
            &app,
            "GET",
            &format!("{PATH}?{DAYS}&sort_by=input_tokens&limit={lim}"),
            None,
            admin["access_token"].as_str(),
        )
        .await;
        assert_eq!(s, 200);
        let rows = r["data"]["users"].as_array().unwrap();
        assert_eq!(rows.len(), n);
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row["input_tokens"], 205 - index);
            assert_eq!(row["user_id"], format!("u{:03}", 205 - index));
        }
    }
}
