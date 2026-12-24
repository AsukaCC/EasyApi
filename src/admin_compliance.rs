mod repo;

use crate::{
    Store,
    auth::{self, Admin},
};
use axum::{
    Json, Router,
    extract::{
        ConnectInfo, DefaultBodyLimit, FromRequestParts, MatchedPath, Request, State,
        rejection::JsonRejection,
    },
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;

// Receipt history remains available to older clients. Access is independent of consent.
const REQUIRE_ACKNOWLEDGEMENT: bool = false;
const VERSION: &str = "v2026.06.10";
const DOC_ZH: &str = "docs/legal/admin-compliance.zh.md";
const DOC_EN: &str = "docs/legal/admin-compliance.en.md";
const ZH: &str = "我已阅读、理解并同意 EasySub2api 部署与运营合规承诺";
const EN: &str = "I have read, understood, and agree to the EasySub2api Deployment and Operation Compliance Commitment";

fn metadata() -> Value {
    let base = "https://github.com/AsukaCC/EasySub2api/blob/main";
    json!({"version":VERSION,"document_path_zh":DOC_ZH,"document_path_en":DOC_EN,"document_url_zh":format!("{base}/{DOC_ZH}"),"document_url_en":format!("{base}/{DOC_EN}")})
}

fn status(receipt: Option<repo::Receipt>) -> Json<Value> {
    let mut data = metadata();
    data["required"] = json!(REQUIRE_ACKNOWLEDGEMENT && receipt.is_none());
    data["ack_phrase_en"] = json!(EN);
    data["ack_phrase_zh"] = json!(ZH);
    if let Some(r) = receipt {
        data["acknowledgement"] = json!(r);
    }
    Json(json!({"code":0,"message":"success","data":data}))
}

pub(crate) async fn accepted_on(
    db: &mut sqlx::SqliteConnection,
    admin_id: &str,
) -> Result<bool, sqlx::Error> {
    Ok(!REQUIRE_ACKNOWLEDGEMENT || repo::receipt(db, admin_id).await?.is_some())
}

pub(crate) async fn guard(
    State(store): State<Store>,
    path: MatchedPath,
    mut req: Request,
    next: Next,
) -> Result<Response, auth::Error> {
    // Use the router's canonical pattern, including the prefix of nested routes.
    if path.as_str().starts_with("/api/v1/admin/") || path.as_str() == "/api/v1/pages" {
        let test_session = crate::system_tests::requires_session(req.method(), path.as_str());
        // The pinned payment router has its own admin group. It shares auth,
        // audit and compliance checks, but not the main admin panel RPM bucket.
        let charge_panel = path.as_str().starts_with("/api/v1/admin/")
            && !path.as_str().starts_with("/api/v1/admin/payment/");
        if path.as_str() == crate::settings::ops::ws::PATH
            && let Some(token) = crate::settings::ops::ws::browser_jwt(req.headers())
        {
            let mut authorization = axum::http::HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|_| auth::Error::InvalidToken)?;
            authorization.set_sensitive(true);
            req.headers_mut()
                .insert(header::AUTHORIZATION, authorization);
            req.headers_mut().remove("x-api-key");
        }
        if let Some(key) = req
            .headers()
            .get("x-api-key")
            .and_then(|h| h.to_str().ok())
            .filter(|s| s.starts_with("adm_sc_"))
        {
            let peer = req
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|p| p.0.ip());
            let client = peer.map(|addr| {
                req.extensions()
                    .get::<crate::TrustedProxies>()
                    .map_or(addr, |proxies| proxies.client_ip(addr, req.headers()))
            });
            let mut audit = crate::audit::KeyRequest::new(&req, client, key);
            let permission = auth::scoped::ScopedPermission::for_route(req.method(), path.as_str());
            let access = async {
                let credential = auth::scoped::KeyCredential::parse(key, client)?;
                let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
                let (owner, policy) = credential
                    .verify_for_request(&mut tx, Some(&mut audit))
                    .await?;
                credential.record_use(&mut tx).await?;
                let active = auth::scoped::active_creator(&mut tx, &owner).await?;
                let accepted = active && accepted_on(&mut tx, &owner).await?;
                tx.commit().await?;
                if !active {
                    return Err(auth::Error::InvalidAdminKey);
                }
                if test_session {
                    return Err(auth::Error::KeyPermission);
                }
                let reader = permission?.authorize(&policy)?;
                Ok((accepted, owner, reader, credential))
            }
            .await;
            let response = match access {
                Ok((accepted, owner, reader, credential)) => {
                    if charge_panel
                        && let Some(response) = crate::settings::rate::admin(&store, &owner).await
                    {
                        response
                    } else if accepted {
                        req.extensions_mut().insert(reader);
                        req.extensions_mut().insert(credential);
                        next.run(req).await
                    } else {
                        locked()
                    }
                }
                Err(error) => {
                    if matches!(error, auth::Error::KeyPermission) {
                        audit.permission_denied();
                    }
                    error.into_response()
                }
            };
            if audit.record(&store, response.status()).await.is_err() {
                eprintln!("Failed to persist scoped admin request audit");
            }
            return Ok(response);
        }
        let claims = store.admin_claims(req.headers())?;
        if test_session && !matches!(claims, auth::AdminProof::Session(_)) {
            return Err(auth::Error::KeyPermission);
        }
        let event = crate::audit::key_lifecycle::Event::new(&req, path.as_str());
        let (owner, accepted, audit) = {
            let mut db = store.0.acquire().await?;
            let admin = Store::admin_on(&mut db, &claims).await?;
            let accepted = accepted_on(&mut db, &admin.id).await?;
            let owner = admin.id.clone();
            let audit = if let Some(event) = event {
                let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id=?")
                    .bind(&admin.id)
                    .fetch_one(&mut *db)
                    .await?;
                let peer = req
                    .extensions()
                    .get::<ConnectInfo<SocketAddr>>()
                    .map(|v| v.0.ip());
                let ip = crate::settings::reported_ip(
                    &mut db,
                    req.headers(),
                    peer,
                    req.extensions().get::<crate::TrustedProxies>(),
                )
                .await?;
                Some((event, admin, email, ip))
            } else {
                None
            };
            (owner, accepted, audit)
        };
        if charge_panel && let Some(response) = crate::settings::rate::admin(&store, &owner).await {
            return Ok(response);
        }
        if let Some((mut event, admin, email, ip)) = audit {
            event.capture_body(&mut req).await;
            let mut response = if accepted {
                next.run(req).await
            } else {
                locked()
            };
            if event
                .record(&store, &admin, email, ip, &mut response)
                .await
                .is_err()
            {
                eprintln!("Failed to persist admin operation audit");
            }
            return Ok(response);
        }
        if !accepted {
            return Ok(locked());
        }
    }
    Ok(next.run(req).await)
}

pub(crate) fn locked() -> Response {
    (StatusCode::LOCKED,[(header::CACHE_CONTROL,"no-store")],Json(json!({"code":"ADMIN_COMPLIANCE_ACK_REQUIRED","message":"administrator compliance acknowledgement is required","metadata":metadata()}))).into_response()
}

pub(crate) fn router(store: Store) -> Router {
    Router::new()
        .route("/api/v1/admin/compliance", get(read))
        .route("/api/v1/admin/compliance/accept", post(accept))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::map_response(|mut res: Response| async move {
            res.headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            res
        }))
        .with_state(store)
}

async fn read(State(store): State<Store>, Admin(who): Admin) -> Result<Json<Value>, auth::Error> {
    let mut db = store.0.acquire().await?;
    Ok(status(repo::receipt(&mut db, &who.id).await?))
}

#[derive(Deserialize)]
struct Input {
    phrase: String,
    #[serde(default)]
    language: String,
}

pub(crate) struct ReportedIp(pub Option<std::net::IpAddr>);

impl FromRequestParts<Store> for ReportedIp {
    type Rejection = auth::Error;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        store: &Store,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|info| info.0.ip());
        let ip = crate::settings::reported_ip(
            &mut *store.0.acquire().await?,
            &parts.headers,
            peer,
            parts.extensions.get::<crate::TrustedProxies>(),
        )
        .await?;
        Ok(Self(ip))
    }
}

async fn accept(
    State(store): State<Store>,
    _: Admin,
    ReportedIp(ip): ReportedIp,
    headers: HeaderMap,
    input: Result<Json<Input>, JsonRejection>,
) -> Result<Response, auth::Error> {
    let Ok(Json(input)) = input else {
        return Err(auth::Error::BadInput);
    };
    if input.phrase.is_empty() {
        return Err(auth::Error::BadInput);
    }
    let expected = if input.language.trim().to_ascii_lowercase().starts_with("zh") {
        ZH
    } else {
        EN
    };
    if input.phrase.trim() != expected {
        return Ok((StatusCode::BAD_REQUEST,Json(json!({"code":400,"reason":"ADMIN_COMPLIANCE_INVALID_PHRASE","message":"confirmation phrase does not match"}))).into_response());
    }
    let ip = ip.map(|addr| addr.to_string());
    let agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let ack = repo::accept(&store, &store.admin_claims(&headers)?, ip.as_deref(), agent).await?;
    Ok(status(Some(ack)).into_response())
}
