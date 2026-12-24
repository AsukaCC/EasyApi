//! Administrative views share the usage owner and filter semantics, never panel-user authorization.
mod account_history;
mod account_usage;
mod aggregation;
pub(crate) use account_usage::{
    account_window_cost, attach_grok_quota_stats, attach_window_costs, authorize_account_usage,
};
mod breakdown;
mod cleanup;
mod dashboard;
mod group_stats;
mod group_summary;
mod keys;
mod overview;
mod profit;
pub(crate) use profit::archived_profit;
mod query_cache;
mod quotas;
mod repo;
mod stats;
mod stats_cache;
mod system;
mod today;
pub(crate) use today::account_window_tokens;
mod users;
use super::{
    Error, Result,
    filters::{Filters, Params, boolean, uuid},
    ok,
};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
};
use axum::{
    Router,
    extract::{FromRef, Path, RawQuery, State},
    http::{HeaderMap, header},
    response::Response,
    routing::get,
};
use chrono_tz::Tz;

impl FromRef<(Store, Tz)> for Store {
    fn from_ref(state: &(Store, Tz)) -> Self {
        state.0.clone()
    }
}

pub(super) fn routes() -> Router<(Store, Tz)> {
    Router::new()
        .merge(today::routes())
        .merge(stats_cache::routes())
        .merge(cleanup::routes())
        .route(aggregation::PATH, axum::routing::post(aggregation::submit))
        .merge(account_usage::routes())
        .route(
            "/api/v1/admin/accounts/{id}/stats",
            get(account_history::read),
        )
        .route("/api/v1/admin/accounts/profit", get(profit::list::handle))
        .route("/api/v1/admin/accounts/{id}/profit", get(profit::detail))
        .route("/api/v1/admin/groups/{id}/stats", get(group_stats::read))
        .route(
            "/api/v1/admin/groups/usage-summary",
            get(group_summary::read),
        )
        .merge(dashboard::routes())
        .merge(quotas::routes())
        .merge(keys::routes())
        .route("/api/v1/admin/users/{id}/usage", get(user_usage))
        .route(
            "/api/v1/admin/dashboard/user-breakdown",
            get(breakdown::handle),
        )
        .route(
            "/api/v1/admin/usage",
            get(|s, q, h, key| read(s, q, h, key, false)),
        )
        .route(
            "/api/v1/admin/accounts/admin-usage",
            get(|s, q, h, key| read(s, q, h, key, true)),
        )
        .route(
            "/api/v1/admin/usage/search-users",
            get(|s, q, h| picker(s, q, h, false, false)),
        )
        .route(
            "/api/v1/admin/accounts/admin-usage/search-users",
            get(|s, q, h| picker(s, q, h, true, false)),
        )
        .route(
            "/api/v1/admin/usage/search-api-keys",
            get(|s, q, h| picker(s, q, h, false, true)),
        )
        .route(
            "/api/v1/admin/accounts/admin-usage/search-api-keys",
            get(|s, q, h| picker(s, q, h, true, true)),
        )
}
async fn picker(
    State((s, _)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    credential: AdminCredential,
    forced: bool,
    keys: bool,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let p = Params::parse(raw.as_deref().unwrap_or(""));
    let data = if keys {
        let owner = p.raw("user_id");
        let owner = (!owner.is_empty())
            .then(|| uuid(owner, "Invalid user_id"))
            .transpose()?;
        repo::key_options(&mut tx, owner.as_deref(), p.raw("q")).await?
    } else {
        repo::user_options(&mut tx, &s.1, forced, p.raw("q")).await?
    };
    tx.commit().await?;
    Ok(ok(data))
}
struct Query {
    f: Filters,
    role: &'static str,
    owner: Option<String>,
    account: Option<String>,
    account_scope: Option<repo::AccountScope>,
    request: Option<String>,
    mismatch: Option<bool>,
    exact: bool,
}
impl Query {
    fn role(p: &Params<'_>, forced: bool) -> Result<&'static str> {
        Ok(if forced {
            "admin"
        } else {
            match p.raw("scope").trim().to_ascii_lowercase().as_str() {
                "all" => "all",
                "" | "regular" => "regular",
                "admin" => "admin",
                _ => {
                    return Err(Error::Http(
                        400,
                        "",
                        "invalid scope, use all, regular, or admin",
                    ));
                }
            }
        })
    }
    fn parse(p: &Params<'_>, zone: Tz, forced: bool, stats: bool) -> Result<Self> {
        // This is a record source, never a role for user or key rankings.
        let role = if !forced && p.raw("scope").trim().eq_ignore_ascii_case("system") {
            "system"
        } else {
            Self::role(p, forced)?
        };
        let id = |k, msg| {
            (!p.raw(k).is_empty())
                .then(|| uuid(p.raw(k), msg))
                .transpose()
        };
        let optional_bool = |k, msg| {
            let raw = p.raw(k).trim();
            (!raw.is_empty()).then(|| boolean(raw, msg)).transpose()
        };
        let exact = !stats
            && optional_bool(
                "exact_total",
                "Invalid exact_total value, use true or false",
            )?
            .unwrap_or(false);
        let mismatch = optional_bool(
            "upstream_model_mismatch",
            "Invalid upstream_model_mismatch value, use true or false",
        )?;
        let request = p.raw("request_id").trim();
        let mut f = Filters::admin(p, zone, stats)?;
        // PostgreSQL ignores a whitespace-only selector and binds all other model names verbatim.
        let model = p.raw("model");
        f.model = (!model.trim().is_empty()).then(|| model.to_owned());
        Ok(Self {
            role,
            exact,
            mismatch,
            owner: id("user_id", "Invalid user_id")?,
            account_scope: None,
            account: id("account_id", "Invalid account_id")?,
            request: (!stats && !request.is_empty()).then(|| request.to_owned()),
            f,
        })
    }
}
async fn read(
    State((s, zone)): State<(Store, Tz)>,
    RawQuery(raw): RawQuery,
    h: HeaderMap,
    credential: AdminCredential,
    forced: bool,
) -> Result<Response> {
    let mut tx = s.0.begin().await?;
    let permission = if forced {
        ScopedPermission::FullAccess
    } else {
        ScopedPermission::UsageRead
    };
    let (_, reader) = credential.access_on(&mut tx, permission).await?;
    let p = Params::parse(raw.as_deref().unwrap_or(""));
    let mut q = Query::parse(&p, zone, forced, false)?;
    repo::check(&mut tx, &mut q).await?;
    let data = repo::list(
        &mut tx,
        &q,
        reader.restricted,
        h.get(header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
    )
    .await?;
    tx.commit().await?;
    Ok(ok(data))
}

async fn user_usage(
    State((store, _)): State<(Store, Tz)>,
    Path(id): Path<String>,
    RawQuery(raw): RawQuery,
    credential: AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, ScopedPermission::UsageRead)
        .await?;
    uuid(id.trim(), "Invalid user ID")?;
    tx.commit().await?;
    let params = Params::parse(raw.as_deref().unwrap_or(""));
    // The pinned service returns this summary for every valid ID, even with recorded usage.
    Ok(ok(
        serde_json::json!({"period":params.get("period").unwrap_or("month"),"total_requests":0,"total_cost":0,"total_tokens":0,"avg_duration_ms":0}),
    ))
}
