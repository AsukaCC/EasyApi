use super::{summary::Config, *};
use crate::accounts::{header_overrides, models, oauth_response};
use reqwest::{
    Client, Url,
    header::{self, HeaderMap, HeaderValue},
};
use tokio::time::{Instant, sleep, timeout_at};

const BASE: &str = "https://cli-chat-proxy.grok.com/v1";
const INVALID: Error = Error::ProxyFailure(
    StatusCode::BAD_REQUEST,
    "GROK_QUOTA_BASE_URL_INVALID",
    "invalid Grok billing URL",
);
const REQUEST: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "GROK_QUOTA_PROBE_REQUEST_FAILED",
    "billing request failed",
);

fn endpoint(store: &Store, raw: &str) -> Result<Url> {
    let parsed = Url::parse(raw.trim()).ok().filter(|u| {
        u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
    });
    let url = parsed.unwrap_or_else(|| Url::parse(BASE).expect("static HTTPS URL"));
    let host = url.host_str().ok_or(INVALID)?;
    let official =
        matches!(host, "api.x.ai" | "cli-chat-proxy.grok.com") || host.ends_with(".api.x.ai");
    let mut url = if official && url.scheme() == "https" && url.port().is_none() {
        if !matches!(url.path().trim_end_matches('/'), "" | "/v1") {
            return Err(INVALID);
        }
        Url::parse(BASE).expect("static HTTPS URL")
    } else {
        store
            .8
            .url_allowlist
            .validated_base(url.as_str())
            .ok_or(INVALID)?
    };
    let path = url.path().trim_end_matches('/');
    url.set_path(&format!(
        "{}/billing",
        if path.is_empty() { "/v1" } else { path }
    ));
    Ok(url)
}

#[derive(Deserialize)]
struct Payload {
    config: Option<Config>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Failure {
    Transport,
    Upstream,
    Invalid,
    Empty,
}
pub(super) struct Window {
    pub code: u16,
    pub summary: Option<BillingSummary>,
    failure: Option<Failure>,
}
impl Window {
    fn failed(code: u16, kind: Failure) -> Self {
        Self {
            code,
            summary: None,
            failure: Some(kind),
        }
    }
    pub(super) fn error_with(&self, other: &Self) -> Option<Error> {
        let (a, b) = (self.failure?, other.failure?);
        Some(if self.code != other.code || a != b {
            Error::GrokBillingParts(self.code, other.code)
        } else {
            match a {
                Failure::Transport => REQUEST,
                Failure::Invalid => Error::ProxyFailure(
                    StatusCode::BAD_GATEWAY,
                    "GROK_QUOTA_BILLING_PARSE_ERROR",
                    "failed to parse billing body",
                ),
                Failure::Empty if self.code != 200 && self.code != 0 => Error::ProxyFailure(
                    StatusCode::BAD_GATEWAY,
                    "GROK_QUOTA_PROBE_UPSTREAM_ERROR",
                    "xAI billing endpoints returned the same upstream error",
                ),
                Failure::Empty => Error::ProxyFailure(
                    StatusCode::BAD_GATEWAY,
                    "GROK_QUOTA_BILLING_EMPTY",
                    "xAI billing endpoints returned no quota data",
                ),
                Failure::Upstream => Error::ProxyFailure(
                    match self.code {
                        401 => StatusCode::UNAUTHORIZED,
                        403 => StatusCode::FORBIDDEN,
                        429 => StatusCode::TOO_MANY_REQUESTS,
                        _ => StatusCode::BAD_GATEWAY,
                    },
                    "GROK_QUOTA_PROBE_UPSTREAM_ERROR",
                    "upstream rejected billing request",
                ),
            }
        })
    }
}

async fn fetch(client: &Client, url: Url, deadline: Instant) -> Window {
    let mut code = 0;
    let result = timeout_at(deadline, async {
        for attempt in 0..2 {
            let response = client.get(url.clone()).send().await;
            code = response.as_ref().map_or(0, |r| r.status().as_u16());
            if attempt == 0 && (response.is_err() || matches!(code, 502..=504)) {
                drop(response);
                sleep(Duration::from_millis(100)).await;
                continue;
            }
            let Ok(resp) = response else {
                return Window::failed(0, Failure::Transport);
            };
            if code >= 400 {
                return Window::failed(code, Failure::Upstream);
            }
            let Ok(payload) = oauth_response::read_json::<Payload>(resp, 1 << 20).await else {
                return Window::failed(code, Failure::Invalid);
            };
            return match payload.config.and_then(Config::summary) {
                Some(summary) => Window {
                    code,
                    summary: Some(summary),
                    failure: None,
                },
                None => Window::failed(code, Failure::Empty),
            };
        }
        Window::failed(0, Failure::Transport)
    })
    .await;
    result.unwrap_or_else(|_| Window::failed(code, Failure::Transport))
}

pub(super) async fn client(
    store: &Store,
    source: &Source,
    url: &Url,
    accept: &'static str,
) -> Result<(Client, HeaderMap)> {
    let credential = |key: &str| {
        source
            .fields
            .credentials
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    let mut headers = HeaderMap::new();
    let mut bearer = HeaderValue::from_str(&format!("Bearer {}", credential("access_token")))
        .map_err(|_| TOKEN)?;
    bearer.set_sensitive(true);
    headers.insert(header::AUTHORIZATION, bearer);
    headers.insert(header::ACCEPT, HeaderValue::from_static(accept));
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::USER_AGENT,
        HeaderValue::from_static(concat!("EasyApi/", env!("CARGO_PKG_VERSION"))),
    );
    headers.extend(header_overrides::effective(&source.fields.credentials));
    let mut builder = Client::builder()
        .no_proxy()
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .default_headers(headers.clone());
    if let Some(proxy) = &source.proxy {
        builder = builder.proxy(proxy.route.clone());
    }
    let client = models::check_destination(builder, url, store.8.url_allowlist.allow_private_hosts)
        .await
        .map_err(|_| INVALID)?
        .build()
        .map_err(|_| REQUEST)?;
    Ok((client, headers))
}

pub(super) async fn both(store: &Store, source: &Source) -> Result<(Window, Window)> {
    let base = source
        .fields
        .credentials
        .get("base_url")
        .and_then(Value::as_str)
        .unwrap_or("");
    let url = endpoint(store, base)?;
    let (client, _) = client(store, source, &url, "application/json").await?;
    let mut week = url.clone();
    week.set_query(Some("format=credits"));
    let deadline = Instant::now() + Duration::from_secs(20);
    Ok(tokio::join!(
        fetch(&client, week, deadline),
        fetch(&client, url, deadline)
    ))
}
