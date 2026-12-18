use super::*;

const CREATE: &str = "admin/groups/models-list-candidates";
const LEAF: &str = "models-list-candidates";

#[tokio::test]
async fn group_read_key_reads_rates_but_cannot_reach_archived_routes() {
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let token = session["access_token"].as_str();
    let id: String = sqlx::query_scalar("SELECT id FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO installation(singleton,native_dispatch) VALUES(1,1);
        INSERT INTO user_group_overrides SELECT 'b',id,1234,17 FROM groups;
        INSERT INTO composite_model_routes(id,group_id,public_model,target_platform) SELECT id,id,'fixture','grok' FROM groups;").execute(&db).await.unwrap();
    sqlx::query("INSERT OR IGNORE INTO user_directory_profiles(user_id,notes) VALUES('b','')")
        .execute(&db)
        .await
        .unwrap();
    let rates = format!("admin/groups/{id}/rate-multipliers");
    let routes = format!("admin/groups/{id}/composite-routes");
    for (policy, allowed) in [
        (json!({"global_permissions":["groups.read"]}), true),
        (
            json!({"rules":[{"permissions":["groups.models.read"],"all_groups":true}]}),
            false,
        ),
    ] {
        let (status, key) = api(
            &app,
            "POST",
            "admin/settings/admin-api-keys",
            Some(json!({"name":"group config reader","enabled":true,"policy":policy})),
            token,
        )
        .await;
        assert_eq!(status, 200);
        for (method, path) in [
            ("GET", &rates),
            ("GET", &routes),
            ("DELETE", &rates),
            ("POST", &routes),
        ] {
            let req = Request::builder()
                .method(method)
                .uri(format!("/api/v1/{path}"))
                .header("x-api-key", key["data"]["key"].as_str().unwrap())
                .body(Body::empty())
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            if path == &routes {
                assert_eq!(res.status(), 404);
            } else if allowed && method == "GET" {
                assert_eq!(res.status(), 200);
                let data: Value =
                    serde_json::from_slice(&to_bytes(res.into_body(), 65536).await.unwrap())
                        .unwrap();
                assert_eq!(data, api(&app, "GET", path, None, token).await.1);
                assert_eq!(data["data"].as_array().unwrap().len(), 1);
            } else {
                assert_eq!(res.status(), 403);
            }
        }
    }
}

#[tokio::test]
async fn scoped_group_write_changes_only_display_config_and_commits_with_event() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let id: String = sqlx::query_scalar("SELECT id FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    let (status,key)=api(&app,"POST","admin/settings/admin-api-keys",Some(json!({"name":"display writer","enabled":true,"policy":{"rules":[{"permissions":["groups.models.write"],"group_ids":[id]}]}})),admin["access_token"].as_str()).await;
    assert_eq!(status, 200);
    let put = async |target: &str, payload: Value| {
        let req = Request::put(format!("/api/v1/admin/groups/{target}"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .header("content-type", "application/json")
            .body(Body::from(payload.to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        (
            res.status().as_u16(),
            serde_json::from_slice::<Value>(&to_bytes(res.into_body(), 65536).await.unwrap())
                .unwrap(),
        )
    };
    let cfg = json!({"enabled":true,"models":[" b ","a","b"]});
    let (status, reply) = put(&id, json!({"models_list_config":cfg})).await;
    assert_eq!(status, 200);
    assert_eq!(
        reply["data"]["models_list_config"],
        json!({"enabled":true,"models":["b","a"]})
    );
    assert_eq!(reply["data"].as_object().unwrap().len(), 4);
    let state = async || {
        sqlx::query_as::<_,(String,i64,i64)>("SELECT admin_config,rate_units,(SELECT count(*) FROM group_scheduler_events WHERE group_id=groups.id) FROM groups WHERE id=?").bind(&id).fetch_one(&db).await.unwrap()
    };
    let saved = state().await;
    for payload in [
        json!({"models_list_config":cfg,"rate_multiplier":2}),
        json!({"models_list_config":cfg,"account_count":0}),
        json!({"models_list_config":{"extra":true}}),
        json!({"models_list_config":{"models":[" "]}}),
        json!({"models_list_config":{"models":["x".repeat(513)]}}),
    ] {
        assert_eq!(put(&id, payload).await.0, 400);
    }
    let other = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO groups(id,name) VALUES(?,'another')")
        .bind(&other)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(put(&other, json!({"rate_multiplier":2})).await.0, 404);
    sqlx::query("CREATE TRIGGER scoped_event_failure BEFORE INSERT ON group_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END").execute(&db).await.unwrap();
    assert_eq!(put(&id, json!({"models_list_config":{}})).await.0, 503);
    assert_eq!(state().await, saved);
}

#[tokio::test]
async fn scoped_list_counts_only_visible_groups_and_all_preserves_platform_filter() {
    let (_dir, app, db) = fixture().await;
    let session = login(&app, "a").await;
    let jwt = session["access_token"].as_str();
    let ids: Vec<_> = (10..14)
        .map(|n| uuid::Uuid::from_u128(n).to_string())
        .collect();
    for (i, (name, platform, status)) in [
        ("Demo hidden", "grok", "active"),
        ("Demo models", "openai", "disabled"),
        ("Demo basic", "openai", "active"),
        ("Other", "openai", "active"),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query("INSERT INTO groups(id,name,platform,status,admin_config) VALUES(?,?,?,?,?)")
            .bind(&ids[i])
            .bind(name)
            .bind(platform)
            .bind(status)
            .bind(r#"{"models_list_config":{"enabled":true,"models":["fixture"]}}"#)
            .execute(&db)
            .await
            .unwrap();
    }
    let (code, key) = api(
        &app,
        "POST",
        "admin/settings/admin-api-keys",
        Some(
            json!({"name":"group reader","enabled":true,"policy":{"rules":[
                {"permissions":["groups.list.read"],"group_ids":ids,"platforms":["openai"]},
                {"permissions":["groups.models.read"],"group_ids":[ids[1]]}
            ]}}),
        ),
        jwt,
    )
    .await;
    assert_eq!(code, 200);
    let read = async |path: &str| {
        let req = Request::get(format!("/api/v1/admin/groups{path}"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), 200);
        serde_json::from_slice::<Value>(&to_bytes(res.into_body(),65536).await.unwrap()).unwrap()["data"].clone()
    };
    let page = read("?search=Demo&page=2&page_size=1").await;
    let basic = json!({"id":ids[2],"name":"Demo basic","platform":"openai","status":""});
    assert_eq!(
        page,
        json!({"items":[basic],"total":2,"pages":2,"page":2,"page_size":1})
    );
    assert_eq!(read("/all?search=Demo").await, json!([basic]));
    let both = read("/all?search=demo&include_inactive=true").await;
    assert_eq!(both.as_array().unwrap().len(), 2);
    assert_eq!(
        both[0],
        json!({"id":ids[1],"name":"Demo models","platform":"openai","models_list_config":{"enabled":true,"models":["fixture"]}})
    );
    assert_eq!(
        read("/all?include_inactive=true&platform=grok").await,
        json!([])
    );
}

#[tokio::test]
async fn group_detail_exposes_only_fields_for_the_matching_rule() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let id: String = sqlx::query_scalar("SELECT id FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    let path = format!("admin/groups/{id}");
    let jwt = admin["access_token"].as_str();
    let (_, detail) = api(&app, "GET", &path, None, jwt).await;
    let group = &detail["data"];
    let base =
        json!({"id":id,"name":group["name"],"platform":group["platform"],"status":group["status"]});
    let model = json!({"id":id,"name":group["name"],"platform":group["platform"],"models_list_config":group["models_list_config"]});
    let rule = |permission: &str, id: &str| json!({"permissions":[permission],"group_ids":[id]});
    for (policy, expected) in [
        (
            json!({"rules":[rule("groups.list.read",&id),rule("groups.models.read",&uuid::Uuid::now_v7().to_string())]}),
            Some(base),
        ),
        (
            json!({"rules":[rule("groups.models.read",&id),rule("groups.list.read",&id)]}),
            Some(model),
        ),
        (
            json!({"rules":[rule("groups.list.read",&uuid::Uuid::now_v7().to_string())]}),
            None,
        ),
        (
            json!({"global_permissions":["groups.read"]}),
            Some(Value::Null),
        ),
    ] {
        let (s, key) = api(
            &app,
            "POST",
            "admin/settings/admin-api-keys",
            Some(json!({"name":"group reader","enabled":true,"policy":policy})),
            jwt,
        )
        .await;
        assert_eq!(s, 200);
        let req = Request::get(format!("/api/v1/{path}"))
            .header("x-api-key", key["data"]["key"].as_str().unwrap())
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            response.status().as_u16(),
            if expected.is_some() { 200 } else { 404 }
        );
        let result: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
        match expected {
            Some(Value::Null) => {
                assert_eq!(result["data"]["rate_multiplier"], group["rate_multiplier"]);
                assert!(result["data"].get("model_routing_enabled").is_none());
            }
            Some(expected) => assert_eq!(result["data"], expected),
            None => assert_eq!(result["message"], "分组不存在"),
        }
    }
}

#[tokio::test]
async fn scoped_candidates_require_group_and_platform_in_the_same_rule() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str();
    let id: String = sqlx::query_scalar("SELECT id FROM groups LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    let other = uuid::Uuid::now_v7().to_string();
    let rule = |group: &str, platform: &str| json!({"permissions":["groups.models.read"],"group_ids":[group],"platforms":[platform]});
    for (policy, status) in [
        (json!({"rules":[rule(&id,"openai")]}), 200),
        (
            json!({"rules":[{"permissions":["groups.models.read"],"all_groups":true}]}),
            200,
        ),
        (
            json!({"rules":[rule(&id,"grok"),rule(&other,"openai")]}),
            404,
        ),
        (json!({"global_permissions":["groups.read"]}), 200),
        (json!({"global_permissions":["models.defaults.read"]}), 403),
    ] {
        let (created, reply) = api(
            &app,
            "POST",
            "admin/settings/admin-api-keys",
            Some(json!({"name":"candidate reader","enabled":true,"policy":policy})),
            jwt,
        )
        .await;
        assert_eq!(created, 200);
        for (suffix, expected) in [
            ("", status),
            ("?platform=grok", if status == 200 { 400 } else { status }),
        ] {
            let req = Request::get(format!("/api/v1/admin/groups/{id}/{LEAF}{suffix}"))
                .header("x-api-key", reply["data"]["key"].as_str().unwrap())
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(req).await.unwrap();
            assert_eq!(response.status().as_u16(), expected);
            let data: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap())
                    .unwrap();
            match expected {
                200 => assert_eq!(data["data"]["models"][0], "gpt-5.6-sol"),
                404 => assert_eq!(data["message"], "分组不存在"),
                400 => assert_eq!(data["message"], "候选模型平台必须与分组一致"),
                _ => {}
            }
        }
    }
}

async fn models(app: &Router, path: &str, jwt: &str) -> Vec<String> {
    let (status, body) = api(app, "GET", path, None, Some(jwt)).await;
    assert_eq!(status, 200);
    let models = serde_json::from_value(body["data"]["models"].clone()).unwrap();
    assert_eq!(
        body,
        json!({"code":0,"message":"success","data":{"models":models}})
    );
    models
}

#[tokio::test]
async fn group_candidates_catalogs_roles_and_group_lookup() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let ordinary = login(&app, "b").await;
    let id: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    let edit = format!("admin/groups/{id}/{LEAF}");
    for path in [CREATE, &edit] {
        assert_eq!(api(&app, "GET", path, None, None).await.0, 401);
        assert_eq!(
            api(&app, "GET", path, None, ordinary["access_token"].as_str())
                .await
                .0,
            403
        );
    }
    let catalog = models(&app, CREATE, jwt).await;
    assert_eq!(catalog.len(), 23);
    assert_eq!(catalog[0], "gpt-5.6-sol");
    assert_eq!(catalog.last().unwrap(), "gpt-image-2.6-sunburst");
    assert_eq!(
        models(&app, &format!("{CREATE}?platform=%20openai%20"), jwt).await,
        catalog
    );
    assert_eq!(models(&app, &edit, jwt).await, catalog);
    for p in [
        "anthropic",
        "grok",
        "opencode_go",
        "gemini",
        "unknown",
        "composite",
    ] {
        for path in [CREATE, &edit] {
            assert!(
                models(&app, &format!("{path}?platform={p}"), jwt)
                    .await
                    .is_empty()
            );
        }
    }
    sqlx::query("UPDATE groups SET platform='typesafe',status='disabled',admin_config=NULL")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", &edit, None, Some(jwt)).await.0, 404);
    let invalid = format!("admin/groups/not-uuid/{LEAF}");
    assert_eq!(
        api(&app, "GET", &invalid, None, Some(jwt)).await,
        (400, json!({"code":400,"message":"Invalid group ID"}))
    );
    sqlx::query("UPDATE groups SET deleted_at=1")
        .execute(&db)
        .await
        .unwrap();
    for p in [
        &edit,
        &format!(
            "admin/groups/{}/{LEAF}?platform=openai",
            uuid::Uuid::now_v7()
        ),
    ] {
        assert_eq!(
            api(&app, "GET", p, None, Some(jwt)).await,
            (
                404,
                json!({"code":404,"reason":"GROUP_NOT_FOUND","message":"group not found"})
            )
        );
    }
    sqlx::query("UPDATE users SET role='user' WHERE id='a'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(api(&app, "GET", CREATE, None, Some(jwt)).await.0, 401);
}

#[tokio::test]
async fn group_candidates_only_add_eligible_bound_mapping_keys() {
    let (_dir, app, db) = fixture().await;
    let admin = login(&app, "a").await;
    let jwt = admin["access_token"].as_str().unwrap();
    let id: String = sqlx::query_scalar("SELECT id FROM groups")
        .fetch_one(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE groups SET admin_config=json_set(admin_config,'$.models_list_config',json('{\"enabled\":true,\"models\":[\"saved-only\"]}'))").execute(&db).await.unwrap();
    let edit = format!("admin/groups/{id}/{LEAF}");
    let rows = ["ready","second","wrong-platform","non-concrete","unbound","deleted","inactive","unschedulable","temp","limited","overload","expired"].into_iter().enumerate().map(|(i,name)| {
        let mapping = match name {
            "ready" => json!({"  alias  ":"hidden-target","gpt-5.6-sol":"duplicate","   ":"blank","wrong-type":2}),
            "second" => json!({"alias":"","another":""}),
            _ => json!({(name):"hidden-target"}),
        };
        json!({"name":name,"type":"apikey","platform":match name { "wrong-platform"=>"gemini","non-concrete"=>"composite",_=>"openai"},
            "priority":i,"credentials":{"api_key":uuid::Uuid::now_v7().to_string(),"model_mapping":mapping}})
    }).collect::<Vec<_>>();
    let res = api(&app,"POST","admin/accounts/data",Some(json!({"skip_default_group_bind":true,"data":{"type":"easysub2api-data","version":1,"accounts":rows,"proxies":[]}})),Some(jwt)).await;
    assert_eq!(res.1["data"]["account_created"], 12);
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,? FROM upstream_accounts WHERE name!='unbound'").bind(&id).execute(&db).await.unwrap();
    sqlx::query("UPDATE upstream_accounts SET deleted_at=1 WHERE name='deleted'")
        .execute(&db)
        .await
        .unwrap();
    for (name, clause) in [
        ("inactive", "status='disabled'"),
        ("unschedulable", "schedulable=0"),
        ("expired", "expires_at=unixepoch(),auto_pause=1"),
        ("limited", "rate_limit_reset_at=unixepoch()+600"),
        ("overload", "overload_until=unixepoch()+600"),
        ("temp", "temp_unschedulable_until=unixepoch()+600"),
        (
            "second",
            "expires_at=1,auto_pause=0,temp_unschedulable_until=unixepoch()-1",
        ),
    ] {
        sqlx::query(&format!("UPDATE upstream_account_data SET {clause} WHERE account_id=(SELECT id FROM upstream_accounts WHERE name=?)")).bind(name).execute(&db).await.unwrap();
    }
    let catalog = models(&app, CREATE, jwt).await;
    let mut expected = catalog.clone();
    expected.extend(["alias".to_string(), "another".to_string()]);
    assert_eq!(models(&app, &edit, jwt).await, expected);
    assert!(
        models(&app, &format!("{edit}?platform=composite"), jwt)
            .await
            .is_empty()
    );
    sqlx::query("UPDATE upstream_account_data SET envelope=zeroblob(50) WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='ready')").execute(&db).await.unwrap();
    let error = api(&app, "GET", &edit, None, Some(jwt)).await;
    assert_eq!(
        error,
        (503, json!({"code":503,"message":"Group data unavailable"}))
    );
    assert_eq!(models(&app, CREATE, jwt).await, catalog);
}
