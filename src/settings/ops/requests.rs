use sqlx::SqliteConnection;

pub(super) const MINUTE: i64 = 60_000_000;
#[derive(sqlx::FromRow)]
pub(super) struct Counts {
    pub success: i64,
    pub tokens: i64,
    pub error_total: i64,
    pub limited: i64,
    pub error_sla: i64,
    pub provider: i64,
    pub provider_429: i64,
    pub provider_529: i64,
    pub switches: i64,
    unknown: i64,
}
impl Counts {
    pub async fn read(
        db: &mut SqliteConnection,
        end: i64,
        minutes: i64,
        platform: &str,
        group: Option<&str>,
    ) -> Result<Option<Self>, sqlx::Error> {
        let end = end.div_euclid(MINUTE) * MINUTE;
        let start = end.saturating_sub(minutes.max(1).saturating_mul(MINUTE));
        sqlx::query_as(concat!(
            include_str!("request_mode.sql"),
            include_str!("request_scope.sql"),
            include_str!("requests.sql")
        ))
        .bind(start)
        .bind(end)
        .bind(platform.trim().to_ascii_lowercase())
        .bind(group)
        .fetch_optional(db)
        .await
    }
    pub fn classified(&self) -> bool {
        self.unknown == 0
    }
    pub fn percentage(&self, kind: &str) -> Option<f64> {
        let total = self.success + self.error_sla;
        if total == 0 || !self.classified() {
            return None;
        }
        let numerator = match kind {
            "success_rate" => self.success,
            "error_rate" => self.error_sla,
            "upstream_error_rate" => self.provider,
            _ => return None,
        };
        Some(((numerator as f64 / total as f64 * 10000.).round() / 10000.) * 100.)
    }
}

#[derive(Default)]
pub(super) struct Latency {
    pub percentiles: [Option<i64>; 4],
    pub average: Option<f64>,
    pub maximum: Option<i64>,
}
pub(super) async fn latency(
    db: &mut SqliteConnection,
    end: i64,
) -> Result<[Latency; 2], sqlx::Error> {
    let mut result = [Latency::default(), Latency::default()];
    let rows =
        sqlx::query_as::<_, (String, i64, f64, f64, i64)>(include_str!("request_latency.sql"))
            .bind(end - MINUTE)
            .bind(end)
            .fetch_all(db)
            .await?;
    for (kind, p, value, avg, max) in rows {
        let target = &mut result[usize::from(kind == "ttft")];
        let index = match p {
            50 => 0,
            90 => 1,
            95 => 2,
            99 => 3,
            _ => unreachable!("fixed percentile"),
        };
        target.percentiles[index] = Some(value as i64);
        target.average = Some(avg);
        target.maximum = Some(max);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    #[tokio::test]
    async fn raw_window_keeps_recovered_provider_errors_and_excludes_business_limits()
    -> anyhow::Result<()> {
        let mut db = SqliteConnection::connect("sqlite::memory:").await?;
        sqlx::migrate!().run(&mut db).await?;
        // Candidate mode with a matched archive that has no successful calls.
        sqlx::query("INSERT INTO installation(singleton,native_dispatch) VALUES(1,0)")
            .execute(&mut db)
            .await?;
        sqlx::query("INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10) VALUES(1,'source',0,'0','0','0')").execute(&mut db).await?;
        sqlx::query("INSERT INTO ops_request_manifest VALUES(1,'source')")
            .execute(&mut db)
            .await?;
        sqlx::raw_sql(
            "INSERT INTO ops_imported_errors VALUES
            ('bad',0,'g','openai',500,503,0,1,0),
            ('recovered',1,'g','openai',200,502,0,1,1),
            ('business',2,'g','openai',429,NULL,1,0,0),
            ('overload',3,'g','openai',503,529,0,1,0),
            ('throttled',4,'g','openai',502,429,0,1,0),
            ('next-minute',60000000,'g','openai',500,500,0,1,0),
            ('another-group',0,'other','openai',500,500,0,1,0)",
        )
        .execute(&mut db)
        .await?;
        let counts = Counts::read(&mut db, MINUTE + 1, 1, "OpenAI", Some("g"))
            .await?
            .unwrap();
        assert_eq!(
            (counts.error_total, counts.error_sla, counts.limited),
            (4, 3, 1)
        );
        assert_eq!(
            (
                counts.provider,
                counts.provider_429,
                counts.provider_529,
                counts.switches
            ),
            (2, 1, 1, 1)
        );
        assert_eq!(counts.percentage("error_rate"), Some(100.));
        assert!((counts.percentage("upstream_error_rate").unwrap() - 66.67).abs() < 1e-9);
        let empty = Counts::read(&mut db, MINUTE, 1, "anthropic", None)
            .await?
            .unwrap();
        assert_eq!(empty.percentage("success_rate"), None);
        Ok(())
    }
}
