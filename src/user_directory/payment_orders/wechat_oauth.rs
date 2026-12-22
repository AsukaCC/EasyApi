use super::{Error, Result, Store};
use crate::payment_resume::WechatClaims;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zeroize::Zeroizing;

const PATH: &str = "/api/v1/auth/oauth/wechat/payment";
const FRONT: &str = "/auth/wechat/payment/callback";
const COOKIES: [&str; 4] = [
    "wechat_payment_oauth_state",
    "wechat_payment_oauth_redirect",
    "wechat_payment_oauth_context",
    "wechat_payment_oauth_scope",
];
type Params = HashMap<String, String>;
fn param<'a>(p: &'a Params, key: &str) -> &'a str {
    p.get(key).map_or("", |v| v.trim())
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Context {
    payment_type: String,
    amount: String,
    order_type: String,
    plan_id: String,
}

fn redirect_path(path: &str) -> String {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['\r', '\n', '\\'])
        || path.contains("://")
        || path.len() > 2048
    {
        return "/purchase".into();
    }
    if path == "/payment" {
        return "/purchase".into();
    }
    if let Some(q) = path.strip_prefix("/payment?") {
        return format!("/purchase?{q}");
    }
    path.into()
}

fn scope(raw: &str) -> &str {
    raw.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .find(|s| matches!(*s, "snsapi_base" | "snsapi_userinfo"))
        .unwrap_or("snsapi_base")
}
fn secure(h: &HeaderMap) -> bool {
    h.get("x-forwarded-proto")
        .and_then(|s| s.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"))
}

fn cookies(res: &mut Response, values: Option<[&str; 4]>, secure: bool) -> Result<()> {
    for (idx, name) in COOKIES.iter().enumerate() {
        let value = values.map_or_else(String::new, |vs| URL_SAFE_NO_PAD.encode(vs[idx]));
        let age = if values.is_some() { 600 } else { 0 };
        let tls = if secure { "; Secure" } else { "" };
        let mut v = HeaderValue::from_str(&format!(
            "{name}={value}; Path={PATH}; HttpOnly; SameSite=Lax; Max-Age={age}{tls}"
        ))
        .map_err(|_| Error::Data)?;
        v.set_sensitive(true);
        res.headers_mut().append(header::SET_COOKIE, v);
    }
    Ok(())
}

fn read_cookie(h: &HeaderMap, name: &str) -> Option<String> {
    let raw = h
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|v| v.trim().split_once('='))
        .find(|(key, _)| *key == name)?
        .1;
    String::from_utf8(URL_SAFE_NO_PAD.decode(raw).ok()?).ok()
}

fn found(url: &str) -> Response {
    (
        StatusCode::FOUND,
        [(header::LOCATION, url), (header::CACHE_CONTROL, "no-store")],
    )
        .into_response()
}

pub(in crate::user_directory) async fn start(
    State(store): State<Store>,
    headers: HeaderMap,
    Query(params): Query<Params>,
) -> Result<Response> {
    if !matches!(param(&params, "order_type"), "" | "balance")
        || !param(&params, "plan_id").is_empty()
    {
        return Err(Error::Protected(
            "INVALID_ORDER_TYPE",
            "only balance recharge is supported",
        ));
    }
    let mut db = store.0.acquire().await?;
    let app = store
        .wechat_payment_app(&mut db)
        .await?
        .ok_or(Error::OrderCreate(
            StatusCode::NOT_FOUND,
            "OAUTH_DISABLED",
            "wechat oauth is disabled",
        ))?;
    let method = param(&params, "payment_type");
    if !matches!(method, "wxpay" | "wxpay_direct") {
        return Err(Error::Protected("", "Invalid payment type"));
    }
    let base: String =
        sqlx::query_scalar("SELECT api_base_url FROM panel_settings WHERE singleton=1")
            .fetch_one(&mut *db)
            .await?;
    let callback = crate::auth::wechat_oauth::callback_url(
        &base,
        &headers,
        "/api/v1/auth/oauth/wechat/payment/callback",
    )
    .ok_or(Error::Data)?;
    let mut random = [0; 32];
    getrandom::fill(&mut random).map_err(|_| Error::Data)?;
    let state = URL_SAFE_NO_PAD.encode(random);
    let scope = scope(param(&params, "scope"));
    let redirect = redirect_path(param(&params, "redirect"));
    let ctx = Context {
        payment_type: method.into(),
        amount: param(&params, "amount").into(),
        order_type: "balance".into(),
        plan_id: String::new(),
    };
    let raw = serde_json::to_string(&ctx).map_err(|_| Error::Data)?;
    let mut url = Url::parse("https://open.weixin.qq.com/connect/oauth2/authorize")
        .map_err(|_| Error::Data)?;
    url.query_pairs_mut().extend_pairs([
        ("appid", app.as_str()),
        ("redirect_uri", &callback),
        ("response_type", "code"),
        ("scope", scope),
        ("state", &state),
    ]);
    url.set_fragment(Some("wechat_redirect"));
    let mut res = found(url.as_str());
    cookies(
        &mut res,
        Some([&state, &redirect, &raw, scope]),
        secure(&headers),
    )?;
    Ok(res)
}

#[derive(Deserialize)]
struct Token {
    #[serde(default)]
    openid: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    errcode: i64,
}

async fn exchange(app: &str, secret: &str, code: &str) -> Option<Token> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .ok()?;
    let mut res = client
        .get("https://api.weixin.qq.com/sns/oauth2/access_token")
        .query(&[
            ("appid", app),
            ("secret", secret),
            ("code", code),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = res.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 1 << 20 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice::<Token>(&bytes)
        .ok()
        .filter(|t| t.errcode == 0)
}
fn fragment(params: &[(&str, &str)]) -> Response {
    let q = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params.iter().copied())
        .finish();
    found(&format!("{FRONT}#{q}"))
}
fn failure(code: &str, message: &str) -> Response {
    fragment(&[("error", code), ("error_message", message)])
}

pub(in crate::user_directory) async fn callback(
    State(store): State<Store>,
    headers: HeaderMap,
    Query(params): Query<Params>,
) -> Result<Response> {
    if !param(&params, "error").is_empty() {
        return Ok(failure("provider_error", "WeChat authorization failed"));
    }
    let state = param(&params, "state");
    let code = param(&params, "code");
    if state.is_empty() || code.is_empty() {
        return Ok(failure("missing_params", "missing code/state"));
    }
    let mut reply = if read_cookie(&headers, COOKIES[0]).as_deref() != Some(state) {
        failure("invalid_state", "invalid oauth state")
    } else {
        complete(&store, &headers, code).await?
    };
    cookies(&mut reply, None, secure(&headers))?;
    Ok(reply)
}
async fn complete(store: &Store, h: &HeaderMap, code: &str) -> Result<Response> {
    let raw = read_cookie(h, COOKIES[2]).unwrap_or_default();
    let ctx = if raw.is_empty() {
        Context::default()
    } else if let Ok(ctx) = serde_json::from_str::<Context>(&raw) {
        ctx
    } else {
        return Ok(failure("invalid_context", "invalid oauth context"));
    };
    if !matches!(ctx.payment_type.as_str(), "" | "wxpay" | "wxpay_direct") {
        return Ok(failure("invalid_context", "invalid oauth context"));
    }
    let redirect = redirect_path(&read_cookie(h, COOKIES[1]).unwrap_or_default());
    let mut db = store.0.acquire().await?;
    let credentials = store.wechat_payment_credentials(&mut db).await?;
    drop(db);
    let Some((app, secret)) = credentials else {
        return Ok(failure("provider_error", "OAUTH_DISABLED"));
    };
    let Some(token) = exchange(&app, &secret, code).await else {
        return Ok(failure(
            "token_exchange_failed",
            "failed to exchange oauth code",
        ));
    };
    let openid = token.openid.trim();
    if openid.is_empty() {
        return Ok(failure("missing_openid", "missing openid"));
    }
    let cookie_scope = read_cookie(h, COOKIES[3]).unwrap_or_default();
    let scp = if token.scope.trim().is_empty() {
        scope(&cookie_scope)
    } else {
        token.scope.trim()
    };
    let claims = WechatClaims {
        openid: openid.into(),
        amt: ctx.amount,
        ot: ctx.order_type,
        pid: ctx.plan_id,
        rd: redirect.clone(),
        scp: scp.into(),
        ..Default::default()
    };
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    let Some(signed) = store.1.payment_resume.issue_wechat(claims, now) else {
        return Ok(failure(
            "invalid_context",
            "failed to encode payment resume context",
        ));
    };
    Ok(fragment(&[
        ("wechat_resume_token", &signed),
        ("redirect", &redirect),
    ]))
}
