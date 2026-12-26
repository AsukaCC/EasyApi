use super::{Error, rate::ClientIp, success};
use crate::{Store, settings::captcha::action::Proof};
use axum::{
    Extension,
    body::Bytes,
    extract::{RawQuery, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use serde_json::json;
pub(super) mod callback;
pub(super) mod first_bind;

struct Config {
    panel: crate::settings::EmailOAuthSettings,
    authorize: Url,
    token: String,
    userinfo: String,
    emails: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Provider {
    Github,
    Google,
}

impl Provider {
    fn name(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Google => "google",
        }
    }
    fn setting(self, field: &str, github: &str, google: &str) -> String {
        std::env::var(format!(
            "{}_OAUTH_{field}",
            self.name().to_ascii_uppercase()
        ))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| {
            match self {
                Self::Github => github,
                Self::Google => google,
            }
            .to_owned()
        })
    }
    async fn config(self, store: &Store) -> Result<Config, Error> {
        let cfg = store.email_oauth_config(self.name()).await?;
        if !cfg.enabled {
            return Err(Error::OAuthDisabled);
        }
        if cfg.client_id.is_empty() {
            return Err(Error::OAuthConfig("oauth client id not configured"));
        }
        if !cfg.secret_configured {
            return Err(Error::OAuthConfig("oauth client secret not configured"));
        }
        let valid = crate::mcp_config::valid_panel_frontend_url;
        let authorize = self.setting(
            "AUTHORIZE_URL",
            "https://github.com/login/oauth/authorize",
            "https://accounts.google.com/o/oauth2/v2/auth",
        );
        let token = self.setting(
            "TOKEN_URL",
            "https://github.com/login/oauth/access_token",
            "https://oauth2.googleapis.com/token",
        );
        let userinfo = self.setting(
            "USERINFO_URL",
            "https://api.github.com/user",
            "https://openidconnect.googleapis.com/v1/userinfo",
        );
        for (url, message) in [
            (&authorize, "oauth authorize url invalid"),
            (&token, "oauth token url invalid"),
            (&userinfo, "oauth userinfo url invalid"),
        ] {
            if !valid(url) {
                return Err(Error::OAuthConfig(message));
            }
        }
        let emails = self.setting("EMAILS_URL", "https://api.github.com/user/emails", "");
        if !emails.is_empty() && !valid(&emails) {
            return Err(Error::OAuthConfig("oauth emails url invalid"));
        }
        if cfg.redirect_url.is_empty() {
            return Err(Error::OAuthConfig("oauth redirect url not configured"));
        }
        if !valid(&cfg.redirect_url) {
            return Err(Error::OAuthConfig("oauth redirect url invalid"));
        }
        let frontend = &cfg.frontend_redirect_url;
        let local = frontend.starts_with('/')
            && !frontend.starts_with("//")
            && !frontend.contains(['\r', '\n', '\\']);
        if !local && !valid(frontend) {
            return Err(Error::OAuthConfig("oauth frontend redirect url invalid"));
        }
        let authorize = Url::parse(&authorize)
            .map_err(|_| Error::OAuthConfig("oauth authorize url invalid"))?;
        Ok(Config {
            panel: cfg,
            authorize,
            token,
            userinfo,
            emails,
        })
    }
    pub(super) async fn authorize_url(self, store: &Store, state: &str) -> Result<Url, Error> {
        let config = self.config(store).await?;
        let cfg = config.panel;
        let mut url = config.authorize;
        let mut query: Vec<_> = url
            .query_pairs()
            .filter(|(key, _)| {
                !matches!(
                    key.as_ref(),
                    "response_type" | "client_id" | "redirect_uri" | "state" | "scope"
                )
            })
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        query.extend([
            ("response_type".to_owned(), "code".to_owned()),
            ("client_id".to_owned(), cfg.client_id),
            ("redirect_uri".to_owned(), cfg.redirect_url),
            (
                "scope".to_owned(),
                self.setting("SCOPES", "read:user user:email", "openid email profile"),
            ),
            ("state".to_owned(), state.to_owned()),
        ]);
        query.sort_by(|left, right| left.0.cmp(&right.0));
        url.query_pairs_mut().clear().extend_pairs(query);
        Ok(url)
    }
}

const GOOGLE_VERIFIER: &str = "google_oauth_verifier";

pub(super) fn add_google_pkce(url: &mut Url) -> Result<String, Error> {
    use sha2::{Digest, Sha256};
    let verifier = super::random_hex::<32>()?;
    url.query_pairs_mut()
        .append_pair("code_challenge_method", "S256")
        .append_pair(
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier)),
        );
    Ok(verifier)
}

pub(super) fn add_cookie(
    headers: &mut HeaderMap,
    name: &str,
    value: &str,
    secure: bool,
) -> Result<(), Error> {
    add_path_cookie(headers, "/api/v1/auth/oauth", name, value, secure)
}
pub(super) fn add_path_cookie(
    headers: &mut HeaderMap,
    path: &str,
    name: &str,
    value: &str,
    secure: bool,
) -> Result<(), Error> {
    let age = if value.is_empty() { 0 } else { 600 };
    let encoded = URL_SAFE_NO_PAD.encode(value);
    let secure = if secure { "; Secure" } else { "" };
    let mut cookie = HeaderValue::from_str(&format!(
        "{name}={encoded}; Path={path}; Max-Age={age}; HttpOnly; SameSite=Lax{secure}"
    ))
    .map_err(|_| Error::Unavailable)?;
    cookie.set_sensitive(true);
    headers.append(header::SET_COOKIE, cookie);
    Ok(())
}

pub(super) async fn start(
    State(store): State<Store>,
    Extension(provider): Extension<Provider>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    method: Method,
    headers: HeaderMap,
    RawQuery(raw): RawQuery,
    body: Bytes,
) -> Result<Response, Error> {
    store.backend_registration_guard().await?;
    let proof = if method == Method::POST {
        serde_json::from_slice(&body).unwrap_or_default()
    } else {
        Proof::default()
    };
    store.verify_action_captcha(proof, ip).await?;
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|_| Error::OAuthState)?;
    let state = URL_SAFE_NO_PAD.encode(random);
    let mut authorize = provider.authorize_url(&store, &state).await?;
    let verifier = (provider == Provider::Google)
        .then(|| add_google_pkce(&mut authorize))
        .transpose()?;
    let params =
        form_urlencoded::parse(raw.as_deref().unwrap_or_default().as_bytes()).collect::<Vec<_>>();
    let param = |key| {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map_or("", |(_, v)| v.trim())
    };
    let redirect = return_path(param("redirect"));
    let affiliate = match param("aff_code") {
        "" => param("aff"),
        v => v,
    };
    let mut response = if method == Method::POST {
        success(json!({"authorize_url":authorize.as_str()})).into_response()
    } else {
        (StatusCode::FOUND, [(header::LOCATION, authorize.as_str())]).into_response()
    };
    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"));
    for (name, value) in [
        ("email_oauth_state", state.as_str()),
        ("email_oauth_redirect", redirect),
        ("email_oauth_provider", provider.name()),
        ("oauth_promo_code", param("promo_code")),
        ("email_oauth_affiliate", affiliate),
    ] {
        add_cookie(response.headers_mut(), name, value, secure)?;
    }
    if let Some(verifier) = verifier {
        add_cookie(response.headers_mut(), GOOGLE_VERIFIER, &verifier, secure)?;
    }
    Ok(response)
}

pub(super) fn return_path(raw: &str) -> &str {
    let path = raw.trim();
    if path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains("://")
        && !path.contains(['\r', '\n', '\\'])
        && path.len() <= 2048
    {
        path
    } else {
        "/dashboard"
    }
}
