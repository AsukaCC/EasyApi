use super::Error;
use crate::Store;
use axum::{extract::FromRequestParts, http::request::Parts};

// Many legacy handlers take HeaderMap. Bind their proof to the principal selected at
// ingress; transaction-time rechecks then cannot silently switch to another administrator.
tokio::task_local! {static GLOBAL_ADMIN: (String,[u8;32]);}
#[derive(Clone)]
pub(crate) enum AdminProof {
    Session(super::Claims),
    Global { tag: [u8; 32], owner: String },
}

#[derive(Clone)]
pub(crate) struct Subject {
    pub id: String,
    pub role: String,
    pub sid: String,
    pub(crate) global_key: Option<[u8; 32]>,
}
pub(crate) struct Admin(pub Subject);

impl<S: Sync + Send> FromRequestParts<S> for Subject
where
    Store: axum::extract::FromRef<S>,
{
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Error> {
        let store = <Store as axum::extract::FromRef<S>>::from_ref(state);
        let claims = store.claims(&parts.headers)?;
        let identity = store.session_identity(&claims).await?;
        Ok(Self {
            id: identity.id,
            role: identity.role,
            sid: claims.sid,
            global_key: None,
        })
    }
}
impl FromRequestParts<Store> for Admin {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, store: &Store) -> Result<Self, Error> {
        let claims = store.admin_claims(&parts.headers)?;
        Store::admin_on(&mut *store.0.acquire().await?, &claims)
            .await
            .map(Self)
    }
}
impl Store {
    pub(crate) fn admin_claims(
        &self,
        headers: &axum::http::HeaderMap,
    ) -> Result<AdminProof, Error> {
        if let Some(raw) = headers.get("x-api-key").filter(|v| !v.is_empty()) {
            if raw.as_bytes().starts_with(b"adm_sc_") {
                return Err(Error::InvalidAdminKey);
            }
            let tag = self.global_admin_digest(raw.as_bytes());
            return GLOBAL_ADMIN
                .try_with(|(owner, expected)| {
                    if tag != *expected {
                        return Err(Error::InvalidAdminKey);
                    }
                    Ok(AdminProof::Global {
                        tag,
                        owner: owner.clone(),
                    })
                })
                .unwrap_or(Err(Error::InvalidAdminKey));
        }
        self.jwt_admin_claims(headers).map(AdminProof::Session)
    }
    pub(crate) fn jwt_admin_claims(
        &self,
        headers: &axum::http::HeaderMap,
    ) -> Result<super::Claims, Error> {
        // Key authentication takes precedence upstream. Never fall through to a JWT for a supplied key.
        if headers.get("x-api-key").is_some_and(|k| !k.is_empty()) {
            return Err(Error::InvalidAdminKey);
        }
        self.claims(headers).map_err(|e| match e {
            Error::MissingHeader | Error::EmptyToken | Error::BadHeader => Error::AdminUnauthorized,
            e => e,
        })
    }
    pub(crate) async fn admin_on(
        db: &mut sqlx::SqliteConnection,
        proof: &AdminProof,
    ) -> Result<Subject, Error> {
        let claims = match proof {
            AdminProof::Global { tag, owner } => {
                if Self::global_admin_owner(db, tag).await? != *owner {
                    return Err(Error::InvalidAdminKey);
                }
                return Ok(Subject {
                    id: owner.clone(),
                    role: "admin".into(),
                    sid: String::new(),
                    global_key: Some(*tag),
                });
            }
            AdminProof::Session(claims) => claims,
        };
        let identity = Self::access_on(db, claims).await?;
        if identity.role != "admin" {
            return Err(Error::AdminRequired);
        }
        Ok(Subject {
            id: identity.id,
            role: identity.role,
            sid: claims.sid.clone(),
            global_key: None,
        })
    }
}

pub(crate) async fn bind_global_admin(
    axum::extract::State(store): axum::extract::State<Store>,
    path: axum::extract::MatchedPath,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, Error> {
    use axum::{Json, extract::ConnectInfo, http::StatusCode, response::IntoResponse};
    use std::net::SocketAddr;
    let admin_route =
        path.as_str().starts_with("/api/v1/admin/") || path.as_str() == "/api/v1/pages";
    let browser_ws = path.as_str() == crate::settings::ops::ws::PATH
        && crate::settings::ops::ws::browser_jwt(req.headers()).is_some();
    let key = req
        .headers()
        .get("x-api-key")
        .filter(|v| !v.is_empty() && !v.as_bytes().starts_with(b"adm_sc_"));
    let Some(key) = key.filter(|_| admin_route && !browser_ws) else {
        return Ok(next.run(req).await);
    };
    if path.as_str().contains("/settings/admin-api-key") {
        let ip = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|p| p.0.ip())
            .map(|ip| {
                req.extensions()
                    .get::<crate::TrustedProxies>()
                    .map_or(ip, |p| p.client_ip(ip, req.headers()))
            });
        let audit = crate::audit::KeyRequest::new(&req, ip, key.to_str().unwrap_or(""));
        audit.record(&store, StatusCode::FORBIDDEN).await?;
        return Ok((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"code":"FORBIDDEN","message":"仅 JWT 管理员可管理密钥"})),
        )
            .into_response());
    }
    let digest = store.global_admin_digest(key.as_bytes());
    let mut tx = store.0.begin().await?;
    let owner = Store::global_admin_owner(&mut tx, &digest).await?;
    tx.commit().await?;
    Ok(GLOBAL_ADMIN.scope((owner, digest), next.run(req)).await)
}
