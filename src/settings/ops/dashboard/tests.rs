use super::{Filter, charts};
use chrono::{TimeDelta, Utc};
use serde_json::json;
use sqlx::{Connection, SqliteConnection};

#[test]
fn explicit_zero_time_and_bucket_boundaries() {
    let end = "2026-01-01T02:00:00Z".parse().unwrap();
    let filter = Filter::parse("end_time=0001-01-01T00:00:00Z&time_range=7d", end).unwrap();
    assert_eq!(filter.start, end - TimeDelta::hours(1));
    assert_eq!(filter.end, end);
    assert_eq!(filter.timeline().count(), 60);
    assert_eq!(filter.timeline().last(), Some(end - TimeDelta::minutes(1)));
    let mut range = Filter {
        start: end,
        ..filter
    };
    assert_eq!(range.timeline().count(), 0);
    for (duration, bucket) in [
        (TimeDelta::hours(2), "1m"),
        (TimeDelta::hours(2) + TimeDelta::seconds(1), "5m"),
        (TimeDelta::days(1), "5m"),
        (TimeDelta::days(1) + TimeDelta::seconds(1), "1h"),
    ] {
        range.start = end - duration;
        assert_eq!(range.bucket().1, bucket);
    }
}

#[tokio::test]
async fn charts_use_matching_source_and_preserve_recovered_switches() {
    let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
    sqlx::migrate!().run(&mut db).await.unwrap();
    sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
        .execute(&mut db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'fixture',0,'0','0','0')")
        .execute(&mut db).await.unwrap();
    let filter = Filter::parse(
        "start_time=1970-01-01T00:00:00Z&end_time=1970-01-01T00:02:00Z&platform=openai",
        chrono::DateTime::<Utc>::UNIX_EPOCH,
    )
    .unwrap();
    assert!(charts::require_source(&mut db, false).await.is_ok());
    assert!(charts::require_source(&mut db, true).await.is_err());
    let Ok(latency) = charts::latency(&mut db, &filter).await else {
        panic!("expected latency data")
    };
    assert_eq!(latency["total_requests"], 0);
    assert_eq!(latency["buckets"].as_array().unwrap().len(), 6);
    sqlx::query("INSERT INTO ops_request_manifest VALUES(1,'different')")
        .execute(&mut db)
        .await
        .unwrap();
    assert!(charts::require_source(&mut db, true).await.is_err());
    sqlx::query("UPDATE ops_request_manifest SET source_id='fixture'")
        .execute(&mut db)
        .await
        .unwrap();
    assert!(charts::require_source(&mut db, true).await.is_ok());
    sqlx::query(
        "INSERT INTO ops_imported_errors VALUES
        ('business',1000,'old-group','openai',429,NULL,1,0,0),
        ('recovered',2000,'old-group','openai',200,529,0,1,2),
        ('failed',3000,'old-group','openai',502,500,0,1,1),
        ('other',4000,NULL,'anthropic',400,NULL,0,0,0),
        ('end',120000000,NULL,'openai',500,NULL,0,1,0)",
    )
    .execute(&mut db)
    .await
    .unwrap();
    let Ok(trend) = charts::throughput(&mut db, &filter).await else {
        panic!("expected throughput data")
    };
    assert_eq!(trend["points"].as_array().unwrap().len(), 2);
    assert_eq!(trend["points"][0]["switch_count"], 3);
    assert_eq!(trend["points"][0]["request_count"], 2);
    assert_eq!(trend["points"][1]["request_count"], 0);
    assert_eq!(
        trend["top_groups"],
        json!([{"group_id":"old-group","group_name":"","request_count":2,"token_consumed":0}])
    );
    let Ok(errors) = charts::errors(&mut db, &filter).await else {
        panic!("expected errors data")
    };
    let first = &errors["points"][0];
    assert_eq!(first["error_count_sla"], 1);
    assert_eq!(first["business_limited_count"], 1);
    assert_eq!(first["upstream_529_count"], 1);
    let Ok(distribution) = charts::distribution(&mut db, &filter).await else {
        panic!("expected distribution data")
    };
    assert_eq!(distribution["total"], 2);
    assert_eq!(
        distribution["items"],
        json!([
            {"status_code":429,"total":1,"sla":0,"business_limited":1},
            {"status_code":500,"total":1,"sla":1,"business_limited":0}
        ])
    );
}

#[test]
fn snapshot_hit_honors_weak_tag_and_preserves_filter_scope() {
    use super::snapshot;
    use crate::user_directory::snapshot::Snapshots;
    use axum::http::{HeaderMap, StatusCode, header};
    let cache = Snapshots::default();
    let f = Filter::parse("time_range=6h", chrono::DateTime::<Utc>::UNIX_EPOCH).unwrap();
    let key = snapshot::key(&f, None);
    let Ok(miss) = snapshot::save(&cache, key, json!({"generated_at":"synthetic"})) else {
        panic!("expected cache miss");
    };
    assert_eq!(miss.headers()["x-snapshot-cache"], "miss");
    let mut headers = HeaderMap::new();
    headers.insert(
        header::IF_NONE_MATCH,
        format!("W/{}", miss.headers()[header::ETAG].to_str().unwrap())
            .parse()
            .unwrap(),
    );
    let Ok(Some(hit)) = snapshot::hit(&cache, key, &headers) else {
        panic!("expected cached response");
    };
    assert_eq!(hit.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(hit.headers()[header::VARY], "If-None-Match");
    assert!(
        snapshot::hit(&cache, snapshot::key(&f, Some("raw")), &headers)
            .ok()
            .unwrap()
            .is_none()
    );
}
