//! 0461 keeps original route records for reconciliation only. Even a historical
//! route that points to OpenAI cannot be previewed, changed or selected.
use super::*;

const ID: &str = "00000000-0000-7000-8000-000000000001";
const PATH: &str = "admin/groups/00000000-0000-7000-8000-000000000001/composite-routes";
const ROUTE: &str = "10000000-0000-7000-8000-000000000001";

pub(super) async fn archive(db: &sqlx::SqlitePool) {
    sqlx::query("UPDATE groups SET platform='composite' WHERE id=?")
        .bind(ID)
        .execute(db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO composite_model_routes(id,group_id,public_model,target_platform,upstream_model,notes) VALUES(?,?,'alias','openai','gpt-test','historic')")
        .bind(ROUTE).bind(ID).execute(db).await.unwrap();
}

pub(super) async fn assert_preserved(db: &sqlx::SqlitePool) {
    let rows: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM composite_model_routes),
        (SELECT count(*) FROM composite_model_routes r JOIN groups g ON g.id=r.group_id WHERE r.id=? AND g.id=? AND g.platform='composite' AND g.deleted_at IS NULL AND r.deleted_at IS NULL AND r.public_model='alias' AND r.target_platform='openai' AND r.upstream_model='gpt-test' AND r.notes='historic' AND r.enabled=1),
        (SELECT count(*) FROM managed_groups WHERE id=?)")
        .bind(ROUTE).bind(ID).bind(ID).fetch_one(db).await.unwrap();
    assert_eq!(rows, (1, 1, 0));
}

#[tokio::test]
async fn archived_routes_reject_all_roles_and_methods() {
    let (_dir, app, db) = native_fixture().await;
    archive(&db).await;
    let admin = login(&app, "a").await;
    let member = login(&app, "b").await;
    let item = format!("{PATH}/{ROUTE}");
    let preview = format!("{PATH}/preview");
    for token in [
        None,
        member["access_token"].as_str(),
        admin["access_token"].as_str(),
    ] {
        for (path, method) in [
            (PATH, "GET"),
            (PATH, "POST"),
            (&item, "PUT"),
            (&item, "DELETE"),
            (&preview, "POST"),
        ] {
            let payload = match method {
                "GET" | "DELETE" => None,
                _ => Some(
                    json!({"model":"alias", "public_model":"new", "target_platform":"openai", "upstream_model":"changed"}),
                ),
            };
            let (status, response) = api(&app, method, path, payload, token).await;
            assert_eq!(status, 404, "{method} {path}");
            assert!(!response.to_string().contains("historic"));
        }
    }
    assert_preserved(&db).await;
}

#[tokio::test]
async fn archived_group_cannot_be_reactivated_or_deleted_by_admin() {
    let (_dir, app, db) = native_fixture().await;
    archive(&db).await;
    let admin = login(&app, "a").await;
    let path = format!("admin/groups/{ID}");
    for method in ["GET", "PUT", "DELETE"] {
        let body = (method == "PUT").then(|| json!({"platform":"openai","name":"promote"}));
        assert_eq!(
            api(&app, method, &path, body, admin["access_token"].as_str())
                .await
                .0,
            404
        );
    }
    assert_preserved(&db).await;
}

#[tokio::test]
async fn archived_key_is_denied_without_rebinding_or_spending() {
    let (_dir, app, db) = native_fixture().await;
    let member = login(&app, "b").await;
    let (status, key) = api(
        &app,
        "POST",
        "keys",
        Some(json!({"group_id":ID,"name":"before"})),
        member["access_token"].as_str(),
    )
    .await;
    assert_eq!(status, 200);
    sqlx::query("UPDATE wallet_balances SET recharge_balance='1.00000000' WHERE user_id='b'")
        .execute(&db)
        .await
        .unwrap();
    archive(&db).await;
    let request = Request::get("/v1/models")
        .header("x-api-key", key["data"]["key"].as_str().unwrap())
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(request).await.unwrap().status(), 403);
    let binding: (String,String,i64) = sqlx::query_as("SELECT k.group_id,w.recharge_balance,(SELECT count(*) FROM wallet_usage_debits) FROM personal_keys k JOIN wallet_balances w ON w.user_id=k.user_id WHERE k.id=?").bind(key["data"]["id"].as_str().unwrap()).fetch_one(&db).await.unwrap();
    assert_eq!(binding, (ID.into(), "1.00000000".into(), 0));
    assert_preserved(&db).await;
}

#[tokio::test]
async fn openai_group_cannot_install_archived_routes() {
    let (_dir, app, db) = native_fixture().await;
    let admin = login(&app, "a").await;
    let token = admin["access_token"].as_str();
    for target in ["openai", "composite", "gemini"] {
        let body = json!({"public_model":"alias","target_platform":target});
        assert_eq!(api(&app, "POST", PATH, Some(body), token).await.0, 404);
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM composite_model_routes")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
}
