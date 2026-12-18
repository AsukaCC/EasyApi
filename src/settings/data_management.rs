//! The pinned upstream keeps these administrator APIs callable after retiring its backup agent.
mod binding;
use crate::{
    Store,
    auth::scoped::AdminCredential,
    proxies::{self, Error as Fault},
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{FromRequest, MatchedPath, Path, Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{MethodFilter, MethodRouter},
};
use serde_json::json;
use std::collections::HashMap;
const SOCKET: &str = "/tmp/easysub2api-datamanagement.sock";
const REASON: &str = "DATA_MANAGEMENT_DEPRECATED";

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Health,
    Read,
    Remove,
    ActivateSource,
    ActivateS3,
    Config,
    TestS3,
    CreateSource,
    UpdateSource,
    CreateS3,
    UpdateS3,
    CreateJob,
}
use Action::*;
const ROUTES: &[(&str, &[(&Method, Action)])] = &[
    (
        "/api/v1/admin/data-management/agent/health",
        &[(&Method::GET, Health)],
    ),
    (
        "/api/v1/admin/data-management/config",
        &[(&Method::GET, Read), (&Method::PUT, Config)],
    ),
    (
        "/api/v1/admin/data-management/sources/{source_type}/profiles",
        &[(&Method::GET, Read), (&Method::POST, CreateSource)],
    ),
    (
        "/api/v1/admin/data-management/sources/{source_type}/profiles/{profile_id}",
        &[(&Method::PUT, UpdateSource), (&Method::DELETE, Remove)],
    ),
    (
        "/api/v1/admin/data-management/sources/{source_type}/profiles/{profile_id}/activate",
        &[(&Method::POST, ActivateSource)],
    ),
    (
        "/api/v1/admin/data-management/s3/test",
        &[(&Method::POST, TestS3)],
    ),
    (
        "/api/v1/admin/data-management/s3/profiles",
        &[(&Method::GET, Read), (&Method::POST, CreateS3)],
    ),
    (
        "/api/v1/admin/data-management/s3/profiles/{profile_id}",
        &[(&Method::PUT, UpdateS3), (&Method::DELETE, Remove)],
    ),
    (
        "/api/v1/admin/data-management/s3/profiles/{profile_id}/activate",
        &[(&Method::POST, ActivateS3)],
    ),
    (
        "/api/v1/admin/data-management/backups",
        &[(&Method::POST, CreateJob), (&Method::GET, Read)],
    ),
    (
        "/api/v1/admin/data-management/backups/{job_id}",
        &[(&Method::GET, Read)],
    ),
];
fn action(method: &Method, path: &str) -> Option<Action> {
    let (_, ops) = ROUTES.iter().find(|(p, _)| *p == path)?;
    ops.iter().find(|(m, _)| *m == method).map(|(_, op)| *op)
}
pub(crate) fn registered(method: &Method, path: &str) -> bool {
    action(method, path).is_some()
}
pub(super) fn routes() -> Router<Store> {
    let mut routes = Router::new();
    for (path, ops) in ROUTES {
        let mut route = MethodRouter::new();
        for (method, _) in *ops {
            route = route.on(
                MethodFilter::try_from((*method).clone()).expect("standard HTTP method"),
                serve,
            );
        }
        routes = routes.route(path, route);
    }
    routes
}

async fn serve(
    State(store): State<Store>,
    actor: AdminCredential,
    matched: MatchedPath,
    Path(params): Path<HashMap<String, String>>,
    req: Request,
) -> Result<Response, Fault> {
    let Some(op) = action(req.method(), matched.as_str()) else {
        return Ok(StatusCode::METHOD_NOT_ALLOWED.into_response());
    };
    let mut db = store.0.begin().await?;
    let step_up = matches!(op, ActivateS3 | CreateS3 | UpdateS3 | CreateJob);
    if let Err(response) =
        super::scoped_keys::admin_access(&mut db, &actor, req.method() != Method::GET, step_up)
            .await
    {
        return Ok(response);
    }
    db.commit().await?;
    if op == Health {
        return Ok(proxies::success(
            json!({"enabled":false,"reason":REASON,"socket_path":SOCKET}),
        ));
    }
    if let Some(source) = params.get("source_type") {
        let source = source.trim();
        if source.is_empty() && op == Read {
            return Err(Fault::Bad("Invalid source_type"));
        }
        if !matches!(source, "postgres" | "redis") {
            return Err(Fault::Bad("source_type must be postgres or redis"));
        }
    }
    let empty_id = params
        .get("profile_id")
        .is_some_and(|id| id.trim().is_empty());
    if empty_id && op != UpdateS3 {
        return Err(Fault::Bad("Invalid profile_id"));
    }
    if params.get("job_id").is_some_and(|id| id.trim().is_empty()) {
        return Err(Fault::Bad("Invalid backup job ID"));
    }
    if matches!(
        op,
        Config | TestS3 | CreateSource | UpdateSource | CreateS3 | UpdateS3 | CreateJob
    ) {
        let body = proxies::body_bytes(Bytes::from_request(req, &store).await)?;
        binding::validate(op, &body)?;
    }
    if empty_id {
        return Err(Fault::Bad("Invalid profile_id"));
    }
    Ok((StatusCode::SERVICE_UNAVAILABLE,Json(json!({"code":503,"message":"data management feature is deprecated","reason":REASON,"metadata":{"socket_path":SOCKET}}))).into_response())
}
