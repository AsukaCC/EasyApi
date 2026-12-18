use super::super::dashboard::time_range_default;
use crate::usage_history::{ListParams, list_pagination};
use sqlx::{QueryBuilder, Sqlite};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum View {
    Legacy,
    Request,
    Provider,
    Correlated,
}

pub(super) struct Filter {
    start: i64,
    end: i64,
    conditions: Vec<&'static str>,
    strings: Vec<(&'static str, String)>,
    codes: Vec<i64>,
    search: String,
    pub page: i64,
    pub size: i64,
    order: &'static str,
    dir: &'static str,
}
impl Filter {
    pub(super) fn parse(
        raw: &ListParams<'_>,
        view: View,
        link: Option<(&'static str, String)>,
    ) -> Result<Self, &'static str> {
        let p = |key| raw.raw(key).trim();
        let (start, end) = time_range_default(
            raw,
            std::time::SystemTime::now().into(),
            if view == View::Correlated { 43200 } else { 60 },
        )?;
        // PostgreSQL's start-inclusive/end-exclusive microsecond timestamps compare against the request instant.
        let us = |date: chrono::DateTime<chrono::Utc>| {
            date.timestamp_micros() + i64::from(!date.timestamp_subsec_nanos().is_multiple_of(1000))
        };
        let mut conditions = Vec::new();
        let mut strings = Vec::new();
        let mut codes = Vec::new();
        if matches!(view, View::Legacy | View::Request) {
            conditions
                .push("(coalesce(e.client_status,0)>=400 OR e.record->>'$.type'='cyber_policy')");
            for (key, expr) in [
                ("error_owner", "lower(e.record->>'$.error_owner')="),
                ("phase", "e.record->>'$.phase'="),
            ] {
                if !p(key).is_empty() {
                    strings.push((expr, p(key).to_lowercase()));
                }
            }
            if !p("model").is_empty() {
                strings.push((
                    "coalesce(e.record->>'$.requested_model',e.record->>'$.model','')=",
                    p("model").into(),
                ));
            }
            if !p("user_query").is_empty() {
                strings.push(("u.email LIKE ", format!("%{}%", p("user_query"))));
            }
            let category = match p("category") {
                "auth" => "e.record->>'$.phase'='auth'",
                "service_unavailable" => "e.record->>'$.phase'='routing'",
                "upstream" => "e.record->>'$.phase' IN ('upstream','network','account_auth')",
                "internal" => "e.record->>'$.phase'='internal'",
                "quota" => "e.record->>'$.type' IN ('billing_error','subscription_error')",
                "rate_limit" => "e.record->>'$.type'='rate_limit_error'",
                "invalid_request" => "e.record->>'$.type'='invalid_request_error'",
                "cyber" => {
                    "(e.record->>'$.phase'='request' AND e.record->>'$.type'='cyber_policy')"
                }
                _ => "",
            };
            if !category.is_empty() {
                conditions.push(category);
            }
        } else {
            conditions.extend([
                "e.record->>'$.phase' IN ('upstream','account_auth')",
                "lower(e.record->>'$.error_owner')='provider'",
            ]);
        }
        if !p("error_source").is_empty() {
            strings.push((
                "lower(e.record->>'$.error_source')=",
                p("error_source").to_lowercase(),
            ));
        }
        if !p("platform").is_empty() {
            strings.push(("e.record->>'$.platform'=", p("platform").into()));
        }
        if view == View::Legacy {
            match p("scope").to_ascii_lowercase().as_str() {
                "admin" => conditions.push("u.role='admin'"),
                "regular" => conditions.push("u.role<>'admin'"),
                "" | "all" => (),
                _ => return Err("Invalid scope, use all, regular, or admin"),
            }
        }
        if view != View::Correlated {
            for (key, expr, msg) in [
                ("group_id", "e.group_id=", "Invalid group_id"),
                ("account_id", "e.account_id=", "Invalid account_id"),
                ("user_id", "e.user_id=", "Invalid user_id"),
                ("api_key_id", "e.key_id=", "Invalid api_key_id"),
            ] {
                if p(key).is_empty()
                    || (matches!(key, "user_id" | "api_key_id") && view != View::Legacy)
                {
                    continue;
                }
                strings.push((expr, super::super::parse_id(p(key)).ok_or(msg)?));
            }
            match p("resolved").to_ascii_lowercase().as_str() {
                "" => (),
                "true" | "1" | "yes" => conditions.push("r.resolved=1"),
                "false" | "0" | "no" => conditions.push("coalesce(r.resolved,0)=0"),
                _ => return Err("Invalid resolved"),
            }
            match p("view").to_ascii_lowercase().as_str() {
                "all" => (),
                "excluded" => conditions.push("e.record->>'$.is_business_limited'=1"),
                _ => conditions.push("coalesce(e.record->>'$.is_business_limited',0)=0"),
            }
            for part in p("status_codes")
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                codes.push(
                    part.parse::<i64>()
                        .ok()
                        .filter(|n| *n >= 0)
                        .ok_or("Invalid status_codes")?,
                );
            }
        }
        if let Some(pair) = link {
            strings.push(pair);
        }
        let (page, upstream_size) = list_pagination(raw, 1000);
        Ok(Self {
            start: us(start),
            end: us(end),
            conditions,
            strings,
            codes,
            search: p("q").into(),
            page,
            size: upstream_size.min(500),
            order: match p("sort_by").to_ascii_lowercase().as_str() {
                "model" => {
                    "coalesce(nullif(trim(e.record->>'$.requested_model'),''),e.record->>'$.model')"
                }
                "status_code" => "e.record->>'$.status_code'",
                _ => "e.created_us",
            },
            dir: if p("sort_order").eq_ignore_ascii_case("asc") {
                " ASC"
            } else {
                " DESC"
            },
        })
    }
    pub(super) fn query(&self, count: bool, detailed: bool) -> QueryBuilder<'_, Sqlite> {
        let mut q = QueryBuilder::new(if count {
            "SELECT count(*) FROM ops_readable_errors e LEFT JOIN users u ON u.id=e.user_id LEFT JOIN ops_error_resolutions r ON r.id=e.id"
        } else if detailed {
            concat!("SELECT e.record, ", include_str!("read.sql"))
        } else {
            concat!("SELECT json_remove(e.record,'$.error_body','$.upstream_status_code','$.upstream_error_message','$.upstream_error_detail',
                '$.upstream_errors','$.auth_latency_ms','$.routing_latency_ms','$.upstream_latency_ms','$.response_latency_ms',
                '$.time_to_first_token_ms','$.is_business_limited','$.api_key_prefix') AS record, ", include_str!("read.sql"))
        });
        q.push(" WHERE e.created_us>=")
            .push_bind(self.start)
            .push(" AND e.created_us<")
            .push_bind(self.end);
        for c in &self.conditions {
            q.push(" AND ").push(*c);
        }
        for (cmp, v) in &self.strings {
            q.push(" AND ").push(*cmp).push_bind(v);
        }
        if !self.codes.is_empty() {
            q.push(" AND e.record->>'$.status_code' IN (SELECT value FROM json_each(")
                .push_bind(serde_json::json!(self.codes).to_string())
                .push("))");
        }
        if !self.search.is_empty() {
            q.push(" AND (");
            let mut s = q.separated(" OR ");
            for col in [
                "e.record->>'$.request_id'",
                "e.record->>'$.client_request_id'",
                "e.record->>'$.message'",
            ] {
                s.push(col)
                    .push_unseparated(" LIKE ")
                    .push_bind_unseparated(format!("%{}%", self.search));
            }
            q.push(")");
        }
        if !count {
            q.push(" ORDER BY ")
                .push(self.order)
                .push(self.dir)
                .push(",e.id")
                .push(self.dir)
                .push(" LIMIT ")
                .push_bind(self.size)
                .push(" OFFSET ")
                .push_bind((self.page - 1) * self.size);
        }
        q
    }
}
