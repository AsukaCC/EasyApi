use super::*;

#[tokio::test]
async fn cleanup_respects_policy_and_microsecond_boundary_across_batches() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("retention.sqlite"))
        .await
        .unwrap();
    let now = 200 * DAY_US;
    let cutoff = now - 180 * DAY_US;
    sqlx::query("WITH RECURSIVE ids(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM ids WHERE n<5001) INSERT INTO audit_logs(id,created_us) SELECT printf('%05d',n),? FROM ids")
        .bind(cutoff-1).execute(&store.0).await.unwrap();
    sqlx::query("INSERT INTO audit_logs(id,created_us) VALUES('boundary',?),('newer',?)")
        .bind(cutoff)
        .bind(cutoff + 1)
        .execute(&store.0)
        .await
        .unwrap();
    sqlx::query("INSERT INTO audit_settings VALUES('audit_log_retention_days','-1')")
        .execute(&store.0)
        .await
        .unwrap();
    assert_eq!(prune(&store, now).await.unwrap(), 0);
    sqlx::query("UPDATE audit_settings SET value='invalid'")
        .execute(&store.0)
        .await
        .unwrap();
    assert_eq!(prune(&store, now).await.unwrap(), 5001);
    assert_eq!(prune(&store, now).await.unwrap(), 0);
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM audit_logs ORDER BY id")
        .fetch_all(&store.0)
        .await
        .unwrap();
    assert_eq!(ids, ["boundary", "newer"]);
}
