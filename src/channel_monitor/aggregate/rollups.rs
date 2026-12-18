use super::{DAY, MINUTE, SECOND};
use sqlx::SqliteConnection;

struct Facts {
    table: &'static str,
    dimensions: &'static str,
    sums: &'static str,
    computed: bool,
    minutes_retention: i64,
}
const TABLES: [Facts; 4] = [
    Facts {
        table: "monitor_metrics",
        dimensions: "platform,group_id,model",
        sums: "success_requests,error_requests,upstream_affected_requests,upstream_attempt_count,input_tokens,output_tokens,cache_creation_tokens,cache_read_tokens,ttft_sum_ms,ttft_count,duration_sum_ms,duration_count",
        computed: true,
        minutes_retention: 7 * DAY,
    },
    Facts {
        table: "monitor_user_metrics",
        dimensions: "platform,group_id,model,user_id",
        sums: "success_requests,error_requests,input_tokens,output_tokens,cache_creation_tokens,cache_read_tokens,ttft_sum_ms,ttft_count,duration_sum_ms,duration_count",
        computed: true,
        minutes_retention: 3 * DAY,
    },
    Facts {
        table: "monitor_error_metrics",
        dimensions: "platform,group_id,model,error_category,taxonomy_version",
        sums: "error_requests",
        computed: false,
        minutes_retention: 7 * DAY,
    },
    Facts {
        table: "monitor_latency_histograms",
        dimensions: "platform,group_id,model,user_id,metric,upper_bound_ms",
        sums: "sample_count",
        computed: false,
        minutes_retention: 7 * DAY,
    },
];
const TIERS: [(i64, i64); 4] = [
    (300, 7 * DAY),
    (3600, 30 * DAY),
    (43200, 45 * DAY),
    (86400, 90 * DAY),
];

pub(super) async fn clear(
    db: &mut SqliteConnection,
    start: i64,
    end: i64,
) -> Result<(), sqlx::Error> {
    for t in TABLES {
        sqlx::query(&format!(
            "DELETE FROM {} WHERE bucket_seconds=60 AND bucket_us>=? AND bucket_us<?",
            t.table
        ))
        .bind(start)
        .bind(end)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

pub(super) async fn rebuild(
    db: &mut SqliteConnection,
    start: i64,
    end: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    for (seconds, _) in TIERS {
        let width = seconds * SECOND;
        let lo = start.div_euclid(width) * width;
        let hi = (end - 1).div_euclid(width) * width + width;
        if seconds >= 43200 && hi - lo == width && end - start <= 10 * MINUTE && end < hi {
            continue;
        }
        for facts in TABLES {
            sqlx::query(&format!(
                "DELETE FROM {} WHERE bucket_seconds=? AND bucket_us>=? AND bucket_us<?",
                facts.table
            ))
            .bind(seconds)
            .bind(lo)
            .bind(hi)
            .execute(&mut *db)
            .await?;
            let aggregates = facts
                .sums
                .split(',')
                .map(|s| format!("sum({s})"))
                .collect::<Vec<_>>()
                .join(",");
            let (computed, stamp) = if facts.computed {
                (",computed_us", ",?5")
            } else {
                ("", "")
            };
            let statement = format!(
                "INSERT INTO {table}(bucket_seconds,bucket_us,{dims},{sums}{computed})
                SELECT ?1,bucket_us/(?1*?2)*(?1*?2),{dims},{aggregates}{stamp} FROM {table}
                WHERE bucket_seconds=60 AND bucket_us>=?3 AND bucket_us<?4 GROUP BY 2,{dims}",
                table = facts.table,
                dims = facts.dimensions,
                sums = facts.sums
            );
            let mut query = sqlx::query(&statement)
                .bind(seconds)
                .bind(SECOND)
                .bind(lo)
                .bind(hi);
            if facts.computed {
                query = query.bind(now);
            }
            query.execute(&mut *db).await?;
        }
    }
    Ok(())
}
pub(super) async fn prune(db: &mut SqliteConnection, now: i64) -> Result<(), sqlx::Error> {
    for t in TABLES {
        let sql = format!(
            "DELETE FROM {} WHERE bucket_seconds=? AND bucket_us<?",
            t.table
        );
        for (seconds, age) in std::iter::once((60, t.minutes_retention)).chain(TIERS) {
            sqlx::query(&sql)
                .bind(seconds)
                .bind(now - age)
                .execute(&mut *db)
                .await?;
        }
    }
    Ok(())
}
