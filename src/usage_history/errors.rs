//! User-facing failed requests are separate from successful usage and admin diagnostics.
mod repo;
use super::{
    Error, Result,
    filters::{self, Params},
    ok,
};
use crate::Store;
use axum::{
    extract::{Path, RawQuery, State},
    http::HeaderMap,
    response::Response,
};
use chrono_tz::Tz;
use serde_json::{Value, json};

struct Query {
    start: Option<i64>,
    end: Option<i64>,
    key: Option<String>,
    model: String,
    status: Option<i64>,
    category: String,
    page: i64,
    size: i64,
    order: &'static str,
    asc: bool,
}
impl Query {
    fn parse(raw: &str, zone: Tz) -> Result<Self> {
        let p = Params::parse(raw);
        let (_, start, end) = filters::date_range(&p, zone)?;
        let (page, size) = filters::pagination(&p, 100);
        let key = p.raw("api_key_id").trim();
        let key = (!key.is_empty())
            .then(|| filters::uuid(key, "Invalid api_key_id"))
            .transpose()?;
        let status = p.raw("status_code").trim();
        let status = (!status.is_empty())
            .then(|| {
                status
                    .parse::<i64>()
                    .ok()
                    .filter(|v| *v >= 0)
                    .ok_or(Error::Http(400, "", "Invalid status_code"))
            })
            .transpose()?;
        let order = match p.raw("sort_by").trim().to_ascii_lowercase().as_str() {
            "model" => "e.model",
            "status_code" => "coalesce(e.upstream_status_code,e.status_code)",
            _ => "e.created_us",
        };
        Ok(Self {
            start,
            end,
            key,
            model: p.raw("model").trim().into(),
            status,
            category: p.raw("category").trim().into(),
            page,
            size,
            order,
            asc: p.raw("sort_order").trim().eq_ignore_ascii_case("asc"),
        })
    }
}

impl repo::Event {
    fn public(self, detail: bool) -> Result<Value> {
        let time = chrono::DateTime::from_timestamp_micros(self.created_us)
            .ok_or(Error::Storage)?
            .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
        let category = match (self.phase.as_str(), self.kind.as_str()) {
            ("auth", _) => "auth",
            ("routing", _) => "service_unavailable",
            ("account_auth" | "upstream" | "network", _) => "upstream",
            ("internal", _) => "internal",
            ("request", "rate_limit_error") => "rate_limit",
            ("request", "billing_error" | "subscription_error") => "quota",
            ("request", "invalid_request_error") => "invalid_request",
            ("request", "cyber_policy") => "cyber",
            _ => "other",
        };
        let mut v = json!({"id":self.id,"created_at":time,"model":self.model,"inbound_endpoint":self.endpoint,"status_code":self.upstream_status_code.unwrap_or(self.status_code),"category":category,"platform":self.platform,"message":self.message,"key_name":self.key_name,"key_deleted":self.key_deleted,"stream":self.stream});
        for (k, x) in [
            ("group_name", self.group_name),
            ("client_ip", self.client_ip),
            ("user_agent", self.user_agent),
        ] {
            if let Some(x) = x.filter(|s| !s.is_empty()) {
                v[k] = json!(x);
            }
        }
        if let Some(n) = self.request_type {
            v["request_type"] = json!(n);
        }
        if detail {
            v["error_body"] = json!(self.error_body.ok_or(Error::Storage)?);
            if let Some(n) = self.upstream_status_code {
                v["upstream_status_code"] = json!(n);
            }
        }
        Ok(v)
    }
}
pub(super) async fn list(
    State((s, zone)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    let owner = s.panel_owner_on(&mut tx, &h).await?;
    repo::check(&mut tx).await?;
    let f = Query::parse(raw.as_deref().unwrap_or(""), zone)?;
    let (count, events) = repo::list(&mut tx, &owner, &f).await?;
    tx.commit().await?;
    let items = events
        .into_iter()
        .map(|e| e.public(false))
        .collect::<Result<Vec<_>>>()?;
    Ok(ok(
        json!({"items":items,"total":count,"page":f.page,"page_size":f.size,"pages":(count/f.size+i64::from(count%f.size!=0)).max(1)}),
    ))
}
pub(super) async fn detail(
    State((s, _)): State<(Store, Tz)>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    let owner = s.panel_owner_on(&mut tx, &h).await?;
    repo::check(&mut tx).await?;
    let id = filters::uuid(&id, "Invalid id")?;
    let event = repo::detail(&mut tx, &owner, &id)
        .await?
        .ok_or(Error::Http(
            404,
            "OPS_ERROR_NOT_FOUND",
            "ops error log not found",
        ))?;
    tx.commit().await?;
    Ok(ok(event.public(true)?))
}
