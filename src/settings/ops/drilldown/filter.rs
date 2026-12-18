use super::super::{dashboard::time_range, parse_id};
use crate::usage_history::{ListParams, list_pagination};
use sqlx::{QueryBuilder, Sqlite};

pub(super) struct Filter {
    start: i64,
    end: i64,
    pub success: bool,
    pub errors: bool,
    dimensions: Vec<(&'static str, String)>,
    keyword: String,
    min: Option<i64>,
    max: Option<i64>,
    slowest: bool,
    pub page: i64,
    pub size: i64,
}
impl Filter {
    pub fn parse(
        p: &ListParams<'_>,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<Self, &'static str> {
        let text = |name| p.raw(name).trim();
        let (start, end) = time_range(p, now)?;
        let mut dimensions = vec![];
        for (field, msg) in [
            ("user_id", "Invalid user_id"),
            ("api_key_id", "Invalid api_key_id"),
            ("account_id", "Invalid account_id"),
            ("group_id", "Invalid group_id"),
        ] {
            if !text(field).is_empty() {
                dimensions.push((field, parse_id(text(field)).ok_or(msg)?));
            }
        }
        for field in ["platform", "model", "request_id"] {
            let raw = text(field);
            if !raw.is_empty() {
                dimensions.push((
                    field,
                    if field == "platform" {
                        raw.to_lowercase()
                    } else {
                        raw.to_owned()
                    },
                ));
            }
        }
        let duration = |key, msg| -> Result<Option<i64>, &'static str> {
            let v = text(key);
            if v.is_empty() {
                Ok(None)
            } else {
                Ok(Some(v.parse::<i64>().ok().filter(|n| *n >= 0).ok_or(msg)?))
            }
        };
        let min = duration("min_duration_ms", "Invalid min_duration_ms")?;
        let max = duration("max_duration_ms", "Invalid max_duration_ms")?;
        let (success, errors) = match text("kind").to_ascii_lowercase().as_str() {
            "" | "all" => (true, true),
            "success" => (true, false),
            "error" => (false, true),
            _ => return Err("invalid kind"),
        };
        let slowest = match text("sort").to_ascii_lowercase().as_str() {
            "" | "created_at_desc" => false,
            "duration_desc" => true,
            _ => return Err("invalid sort"),
        };
        let (page, size) = list_pagination(p, 1000);
        let ceil = |v: chrono::DateTime<chrono::Utc>| {
            v.timestamp_micros() + i64::from(!v.timestamp_subsec_nanos().is_multiple_of(1000))
        };
        Ok(Self {
            start: ceil(start),
            end: ceil(end),
            success,
            errors,
            dimensions,
            keyword: text("q").to_lowercase(),
            min,
            max,
            slowest,
            page,
            size: size.min(100),
        })
    }
    pub fn query(&self, archive: bool, count: bool) -> QueryBuilder<'_, Sqlite> {
        let mut q = QueryBuilder::new("WITH bounds AS (SELECT ");
        q.push_bind(self.start)
            .push(" AS lo,")
            .push_bind(self.end)
            .push(" AS hi), combined AS (");
        if self.success {
            q.push(if archive {
                include_str!("archive.sql")
            } else {
                include_str!("native.sql")
            });
        }
        if self.errors {
            if self.success {
                q.push(" UNION ALL ");
            }
            q.push(include_str!("errors.sql"));
        }
        q.push(if count {
            ") SELECT count(*) FROM combined WHERE 1=1"
        } else {
            ") SELECT * FROM combined WHERE 1=1"
        });
        for (field, value) in &self.dimensions {
            q.push(" AND ").push(*field).push("=").push_bind(value);
        }
        if !self.keyword.is_empty() {
            q.push(" AND (");
            let mut parts = q.separated(" OR ");
            for field in ["request_id", "model", "message"] {
                parts
                    .push("lower(coalesce(")
                    .push_unseparated(field)
                    .push_unseparated(",'')) LIKE ")
                    .push_bind_unseparated(format!("%{}%", self.keyword))
                    .push_unseparated(" ESCAPE '\\'");
            }
            q.push(")");
        }
        if let Some(min) = self.min {
            q.push(" AND duration_ms>=").push_bind(min);
        }
        if let Some(max) = self.max {
            q.push(" AND duration_ms<=").push_bind(max);
        }
        if !count {
            q.push(" ORDER BY ");
            if self.slowest {
                q.push("duration_ms DESC NULLS LAST,");
            }
            q.push("created_us DESC,kind,stable_id DESC LIMIT ")
                .push_bind(self.size)
                .push(" OFFSET ")
                .push_bind((self.page - 1) * self.size);
        }
        q
    }
}
