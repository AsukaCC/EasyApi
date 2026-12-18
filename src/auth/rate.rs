use super::Error;
use axum::{
    extract::{ConnectInfo, Request, State},
    middleware::Next,
    response::Response,
};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Buckets {
    entries: HashMap<(IpAddr, Bucket), (Instant, u32)>,
    swept: Option<Instant>,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Bucket {
    Register,
    McpRegister,
    McpTransport,
    McpExchange,
    McpRevoke,
    Reset,
    Forgot,
    SendCode,
    PendingSendCode,
    PendingCreate,
    PendingBind,
    WechatBind,
    WechatCreate,
    WechatComplete,
    DingtalkComplete,
    DingtalkBind,
    DingtalkCreate,
    OidcComplete,
    OidcCreate,
    OidcBind,
    Promo,
    Invitation,
    GithubStart,
    WechatStart,
    OidcStart,
    DingtalkStart,
    GoogleStart,
    PendingExchange,
    GithubComplete,
    GoogleComplete,
    Password,
    SecondFactor,
    Refresh,
    Enrollment,
    PasskeyBegin,
    PasskeyFinish,
}
#[derive(Clone, Default)]
pub(super) struct Limiter(Arc<Mutex<Buckets>>);
#[derive(Clone, Copy)]
pub(super) struct ClientIp(pub IpAddr);
impl Limiter {
    fn admit(&self, ip: IpAddr, bucket: Bucket) -> Result<(), Error> {
        match self.retry_after(ip, bucket)? {
            Some(_) => Err(Error::Rate),
            None => Ok(()),
        }
    }

    fn retry_after(&self, ip: IpAddr, bucket: Bucket) -> Result<Option<u64>, Error> {
        let mut buckets = self.0.lock().map_err(|_| Error::Unavailable)?;
        let now = Instant::now();
        let window = Duration::from_secs(60);
        if buckets.swept.is_none_or(|t| now - t >= window) {
            buckets.entries.retain(|_, (t, _)| now - *t < window);
            buckets.swept = Some(now);
        }
        let key = (ip, bucket);
        if buckets.entries.len() >= 8192 && !buckets.entries.contains_key(&key) {
            return Ok(Some(window.as_secs()));
        }
        let entry = buckets.entries.entry(key).or_insert((now, 0));
        if now - entry.0 >= window {
            *entry = (now, 0);
        }
        let limit = match bucket {
            Bucket::Register | Bucket::SendCode | Bucket::PendingSendCode | Bucket::Forgot => 5,
            Bucket::McpTransport => 600,
            Bucket::McpRegister => 10,
            Bucket::McpExchange | Bucket::McpRevoke => 60,
            Bucket::Refresh => 30,
            Bucket::Promo
            | Bucket::Invitation
            | Bucket::Reset
            | Bucket::GithubComplete
            | Bucket::GoogleComplete
            | Bucket::PendingBind
            | Bucket::PendingCreate
            | Bucket::OidcCreate
            | Bucket::DingtalkComplete
            | Bucket::DingtalkCreate
            | Bucket::OidcComplete
            | Bucket::WechatComplete
            | Bucket::WechatCreate => 10,
            _ => 20,
        };
        if entry.1 >= limit {
            return Ok(Some(window.as_secs() - (now - entry.0).as_secs()));
        }
        entry.1 += 1;
        Ok(None)
    }
}
pub(super) async fn check(
    State((store, limiter)): State<(super::Store, Limiter)>,
    mut req: Request,
    next: Next,
) -> Result<Response, Error> {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|addr| addr.0.ip());
    let ip = crate::settings::reported_ip(
        &mut *store.0.acquire().await?,
        req.headers(),
        peer,
        req.extensions().get::<crate::TrustedProxies>(),
    )
    .await?
    .unwrap_or(Ipv4Addr::UNSPECIFIED.into());
    let path = req.uri().path();
    let mcp = match path {
        "/api/v1/mcp" => Some(Bucket::McpTransport),
        "/api/v1/mcp/oauth/register" => Some(Bucket::McpRegister),
        "/api/v1/mcp/oauth/token" => Some(Bucket::McpExchange),
        "/api/v1/mcp/oauth/revoke" => Some(Bucket::McpRevoke),
        _ => None,
    };
    if let Some(bucket) = mcp {
        let network = match ip.to_canonical() {
            IpAddr::V6(v) => IpAddr::V6((u128::from(v) & (u128::MAX << 64)).into()),
            v => v,
        };
        if let Some(seconds) = limiter.retry_after(network, bucket)? {
            use axum::{
                Json,
                http::{StatusCode, header::RETRY_AFTER},
                response::IntoResponse,
            };
            return Ok((StatusCode::TOO_MANY_REQUESTS,[(RETRY_AFTER,seconds.to_string())],
                Json(serde_json::json!({"error":"rate limit exceeded","message":"Too many requests, please try again later"}))).into_response());
        }
        req.extensions_mut().insert(ClientIp(ip));
        return Ok(next.run(req).await);
    }
    let oauth =
        if path.ends_with("/oauth/wechat/start") || path.ends_with("/oauth/wechat/bind/start") {
            store.backend_registration_guard().await?;
            Some(Bucket::WechatStart)
        } else if path.ends_with("/oauth/dingtalk/start")
            || path.ends_with("/oauth/dingtalk/bind/start")
        {
            store.backend_registration_guard().await?;
            Some(Bucket::DingtalkStart)
        } else if path.ends_with("/oauth/oidc/start") || path.ends_with("/oauth/oidc/bind/start") {
            store.backend_registration_guard().await?;
            Some(Bucket::OidcStart)
        } else if path.ends_with("/oauth/github/start") {
            Some(Bucket::GithubStart)
        } else if path.ends_with("/oauth/google/start") {
            Some(Bucket::GoogleStart)
        } else {
            None
        };
    if let Some(bucket) = oauth {
        if req.method() == axum::http::Method::POST {
            limiter.admit(ip, bucket)?;
        }
        req.extensions_mut().insert(ClientIp(ip));
        return Ok(next.run(req).await);
    }
    limiter.admit(
        ip,
        if path.ends_with("/reset-password") {
            Bucket::Reset
        } else if path.ends_with("/oauth/github/complete-registration") {
            Bucket::GithubComplete
        } else if path.ends_with("/oauth/google/complete-registration") {
            Bucket::GoogleComplete
        } else if path.ends_with("/oauth/oidc/complete-registration") {
            Bucket::OidcComplete
        } else if path.ends_with("/oauth/oidc/bind-login") {
            Bucket::OidcBind
        } else if path.ends_with("/oauth/oidc/create-account") {
            Bucket::OidcCreate
        } else if path.ends_with("/oauth/dingtalk/complete-registration") {
            Bucket::DingtalkComplete
        } else if path.ends_with("/oauth/dingtalk/bind-login") {
            Bucket::DingtalkBind
        } else if path.ends_with("/oauth/dingtalk/create-account") {
            Bucket::DingtalkCreate
        } else if path.ends_with("/oauth/wechat/complete-registration") {
            Bucket::WechatComplete
        } else if path.ends_with("/oauth/pending/exchange") {
            Bucket::PendingExchange
        } else if path.ends_with("/forgot-password") {
            Bucket::Forgot
        } else if path.ends_with("/register") {
            Bucket::Register
        } else if path.ends_with("/oauth/pending/bind-login") {
            Bucket::PendingBind
        } else if path.ends_with("/oauth/wechat/bind-login") {
            Bucket::WechatBind
        } else if path.ends_with("/oauth/pending/create-account") {
            Bucket::PendingCreate
        } else if path.ends_with("/oauth/wechat/create-account") {
            Bucket::WechatCreate
        } else if path.ends_with("/oauth/pending/send-verify-code") {
            Bucket::PendingSendCode
        } else if path.ends_with("/send-verify-code") {
            Bucket::SendCode
        } else if path.ends_with("/validate-promo-code") {
            Bucket::Promo
        } else if path.ends_with("/validate-invitation-code") {
            Bucket::Invitation
        } else if path.ends_with("/login") {
            Bucket::Password
        } else if path.ends_with("/2fa") {
            Bucket::SecondFactor
        } else if path.ends_with("/refresh") {
            Bucket::Refresh
        } else if path.ends_with("/passkey/login/begin") {
            Bucket::PasskeyBegin
        } else if path.ends_with("/passkey/login/finish") {
            Bucket::PasskeyFinish
        } else {
            Bucket::Enrollment
        },
    )?;
    req.extensions_mut().insert(ClientIp(ip));
    Ok(next.run(req).await)
}
