use sqlx::SqliteConnection;

pub(crate) const CATEGORY: &str = include_str!("error_category.sql");
const NIL: &str = "00000000-0000-0000-0000-000000000000";
const COMMON: &str = "success_requests,error_requests,input_tokens,output_tokens,cache_creation_tokens,cache_read_tokens,ttft_sum_ms,ttft_count,duration_sum_ms,duration_count";
const SUMS:&str="count(DISTINCT request_key) FILTER(WHERE paid AND raw_kind NOT IN (4,6)),0,
    coalesce(sum(input_tokens) FILTER(WHERE paid),0),coalesce(sum(output_tokens) FILTER(WHERE paid),0),
    coalesce(sum(cache_create) FILTER(WHERE paid),0),coalesce(sum(cache_read) FILTER(WHERE paid),0),
    coalesce(sum(first_token_ms) FILTER(WHERE paid),0),count(first_token_ms) FILTER(WHERE paid),
    coalesce(sum(duration_ms) FILTER(WHERE paid),0),count(duration_ms) FILTER(WHERE paid)";

pub(super) async fn rebuild(
    db: &mut SqliteConnection,
    archive: bool,
    start: i64,
    end: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    let source = if archive {
        include_str!("usage_legacy.sql")
    } else {
        include_str!("usage_native.sql")
    };
    sqlx::query(&format!(
        "CREATE TEMP TABLE monitor_usage_window AS {source}"
    ))
    .bind(start)
    .bind(end)
    .execute(&mut *db)
    .await?;
    let errors = if archive {
        "SELECT id,request_tag,created_us,user_id,group_id,platform,model,category,upstream_affected,upstream_attempts
         FROM monitor_imported_errors WHERE created_us>=?1 AND created_us<?2".to_string()
    } else {
        format!("SELECT id,coalesce(monitor_request,'error:'||id) request_tag,created_us,user_id,group_id,
            lower(coalesce(nullif(trim(platform),''),'unknown')) platform,coalesce(nullif(trim(model),''),'unknown') model,
            coalesce(monitor_category,{CATEGORY}) category,
            (upstream_status_code IS NOT NULL OR error_owner='provider' OR monitor_attempts>0) upstream_affected,
            monitor_attempts upstream_attempts FROM (
            SELECT *,kind error_type,CASE phase WHEN 'upstream' THEN 'provider' WHEN 'internal' THEN 'system' ELSE '' END error_owner,
            lower(kind||' '||message||' '||error_body) diagnostic FROM user_error_events
            WHERE created_us>=?1 AND created_us<?2 AND is_count_tokens=0 AND (status_code>=400 OR kind='cyber_policy'))")
    };
    // Any eligible row before start loses to an eligible in-window row of the
    // same request. A request whose winner is before start contributes no row.
    sqlx::query(&format!("CREATE TEMP TABLE monitor_error_window AS
        SELECT created_us/60000000*60000000 bucket_us,platform,coalesce(group_id,'{NIL}') group_id,
            model,user_id,category,upstream_affected,upstream_attempts FROM
        (SELECT *,row_number() OVER(PARTITION BY request_tag ORDER BY created_us DESC,id DESC) pos FROM ({errors})) WHERE pos=1"))
        .bind(start).bind(end).execute(&mut *db).await?;

    for (table, user, extra, zeros) in [
        (
            "monitor_metrics",
            "",
            "upstream_affected_requests,upstream_attempt_count,",
            "0,0,",
        ),
        ("monitor_user_metrics", ",user_id", "", ""),
    ] {
        let dims = format!("bucket_us,platform,group_id,model{user}");
        let user_filter = if user.is_empty() {
            ""
        } else {
            "WHERE user_id IS NOT NULL"
        };
        sqlx::query(&format!(
            "INSERT INTO {table}({dims},{extra}{COMMON},computed_us)
            SELECT {dims},{zeros}{SUMS},? FROM monitor_usage_window {user_filter} GROUP BY {dims}"
        ))
        .bind(now)
        .execute(&mut *db)
        .await?;
        let (upstream, update) = if user.is_empty() {
            (
                "sum(upstream_affected),sum(upstream_attempts),",
                "upstream_affected_requests=excluded.upstream_affected_requests,upstream_attempt_count=excluded.upstream_attempt_count,",
            )
        } else {
            ("", "")
        };
        sqlx::query(&format!("INSERT INTO {table}({dims},{extra}{COMMON},computed_us)
            SELECT {dims},{upstream}0,count(*),0,0,0,0,0,0,0,0,? FROM monitor_error_window {user_filter} GROUP BY {dims}
            ON CONFLICT DO UPDATE SET {update}error_requests=excluded.error_requests,computed_us=excluded.computed_us"))
            .bind(now).execute(&mut *db).await?;
    }
    sqlx::query("INSERT INTO monitor_error_metrics(bucket_us,platform,group_id,model,error_category,taxonomy_version,error_requests)
        SELECT bucket_us,platform,group_id,model,category,1,count(*) FROM monitor_error_window GROUP BY bucket_us,platform,group_id,model,category").execute(&mut *db).await?;
    sqlx::query(include_str!("histograms.sql"))
        .execute(&mut *db)
        .await?;
    sqlx::query("DROP TABLE temp.monitor_usage_window")
        .execute(&mut *db)
        .await?;
    sqlx::query("DROP TABLE temp.monitor_error_window")
        .execute(db)
        .await?;
    Ok(())
}
