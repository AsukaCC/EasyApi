//! Read-only diagnostics for the process configuration used by Grok.
use super::{
    AUTHORIZE_URL, REDIRECT_URI, TOKEN_URL, env, env_switch, private_reply, validate_oauth_endpoint,
};
use crate::{
    Store,
    accounts::{Error, openai_oauth},
    auth::scoped::{AdminCredential, ScopedPermission},
};
use axum::{
    extract::State,
    response::{Response, Result},
};
use reqwest::Url;
use serde_json::{Value, json};
use std::net::IpAddr;

#[derive(Clone, Copy)]
enum Kind {
    Base,
    OAuth,
    Redirect,
}

impl Kind {
    fn validate(self, url: &mut Url, relaxed: bool) -> std::result::Result<(), &'static str> {
        if matches!(self, Self::OAuth) {
            return validate_oauth_endpoint(url, relaxed);
        }
        let host = url.host_str().ok_or("invalid host")?;
        if !matches!(url.scheme(), "https" | "http") {
            return Err("invalid url scheme");
        }
        if url.port() == Some(0) {
            return Err("invalid port");
        }
        if relaxed || matches!(self, Self::Redirect) {
            return Ok(());
        }
        if url.scheme() != "https" {
            return Err("invalid url scheme");
        }
        if host == "localhost"
            || host.ends_with(".localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| !crate::proxies::public_destination(ip))
        {
            return Err("host is not allowed");
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("base URL must not include userinfo");
        }
        if url.query().is_some() {
            return Err("base URL must not include a query");
        }
        if url.fragment().is_some() {
            return Err("base URL must not include a fragment");
        }
        let official =
            matches!(host, "api.x.ai" | "cli-chat-proxy.grok.com") || host.ends_with(".api.x.ai");
        let path = crate::accounts::http_destination::escaped_path(url);
        let path = path.trim_end_matches('/');
        if official && !matches!(path, "" | "/v1") {
            return Err("base URL path must be /v1");
        }
        url.set_path(if path.is_empty() { "/v1" } else { path });
        Ok(())
    }

    fn check(self, raw: &str, default: &str, relaxed: bool) -> Value {
        let raw = raw.trim();
        let value = if raw.is_empty() { default } else { raw };
        let mut url = Url::parse(value).ok().filter(|u| {
            u.has_host()
                && value.split_once("://").is_some_and(|(scheme, authority)| {
                    scheme.eq_ignore_ascii_case(u.scheme()) && !authority.starts_with('/')
                })
        });
        let validity = url
            .as_mut()
            .ok_or("invalid url")
            .and_then(|u| self.validate(u, relaxed));
        // Never fall back to the raw setting for parse failures; it can contain a credential.
        let display = url
            .map(|mut u| {
                let _ = u.set_password(None);
                let _ = u.set_username("");
                u.set_query(None);
                u.set_fragment(None);
                u.as_str().trim_end_matches('/').to_owned()
            })
            .unwrap_or_default();
        let mut check = json!({"value":display,"valid":validity.is_ok()});
        if let Err(reason) = validity {
            check["error"] = reason.into();
        }
        if raw.is_empty() {
            check["is_default"] = true.into();
        }
        check
    }
}

pub(in crate::accounts) async fn capabilities(
    State(store): State<Store>,
    actor: AdminCredential,
) -> Result<Response> {
    authorize(&store, &actor).await?;
    Ok(private_reply(
        json!({"password_auth_enabled":store.8.grok_password_auth_enabled}),
    ))
}

pub(in crate::accounts) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
) -> Result<Response> {
    authorize(&store, &actor).await?;
    let relaxed = env_switch("XAI_ALLOW_UNSAFE_URL_OVERRIDES");
    Ok(private_reply(json!({
        "base_url": Kind::Base.check(&env("XAI_BASE_URL",""),"https://api.x.ai/v1",relaxed),
        "oauth_authorize_url": Kind::OAuth.check(&env("XAI_OAUTH_AUTHORIZE_URL",""), AUTHORIZE_URL, relaxed),
        "oauth_token_url": Kind::OAuth.check(&env("XAI_OAUTH_TOKEN_URL",""), TOKEN_URL, relaxed),
        "oauth_redirect_uri": Kind::Redirect.check(&env("XAI_OAUTH_REDIRECT_URI",""),REDIRECT_URI,relaxed),
        "unsafe_url_overrides":relaxed,
        "unsafe_high_concurrency":env_switch("XAI_GROK_UNSAFE_ALLOW_CONCURRENCY_GT_ONE"),
        "public_gateway_scope":"responses_only",
        "proxy_policy":"account_proxy_optional; OAuth URLs use trusted-host allowlists; API-key base URLs require public HTTPS unless unsafe overrides are enabled"
    })))
}

async fn authorize(store: &Store, actor: &AdminCredential) -> Result<()> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    openai_oauth::authorized(&mut tx, actor, ScopedPermission::FullAccess).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_base_and_callback_follow_different_policies() {
        let base = |s| Kind::Base.check(s, "https://api.x.ai/v1", false);
        assert_eq!(
            base("  "),
            json!({"value":"https://api.x.ai/v1","valid":true,"is_default":true})
        );
        assert_eq!(
            base("https://eu-west-1.api.x.ai/")["value"],
            "https://eu-west-1.api.x.ai/v1"
        );
        assert_eq!(base("https://api.x.ai/custom")["valid"], false);
        assert_eq!(
            base("https://relay.example.test/custom/")["value"],
            "https://relay.example.test/custom"
        );
        assert_eq!(base("http://127.0.0.1:8080/")["valid"], false);
        assert_eq!(
            Kind::Redirect.check("http://127.0.0.1:56121/callback", "", false)["valid"],
            true
        );
    }
}
