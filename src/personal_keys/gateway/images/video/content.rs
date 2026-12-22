use super::*;
use crate::accounts::openai_ws::Destination;
use crate::personal_keys::gateway::responses_ws::http;
use axum::{
    body::{Body, Bytes},
    http::{HeaderMap, HeaderValue, StatusCode},
};
use percent_encoding::percent_decode_str;
use reqwest::Url;

pub(super) fn failure() -> Error {
    Error::new(502, "upstream_error", "Upstream video request failed")
}

fn video_url(doc: &Value) -> Option<&str> {
    doc["video"]["url"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
pub(super) fn billable(doc: &Value) -> bool {
    doc["status"]
        .as_str()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("done"))
        && video_url(doc).is_some()
}
fn relay(raw: &str, task: &str) -> bool {
    // Inspect only the path. The authority in a response never determines
    // where the relay credential will be sent.
    let Ok(uri) = raw.trim().parse::<axum::http::Uri>() else {
        return false;
    };
    let mut segments = uri.path().trim_matches('/').rsplit('/');
    segments.next() == Some("content")
        && segments
            .next()
            .is_some_and(|s| percent_decode_str(s).eq(task.bytes()))
        && segments.next() == Some("videos")
}
pub(super) fn signed_url(doc: &Value, task: &str) -> Result<Option<Url>> {
    let Some(raw) = video_url(doc) else {
        return Ok(None);
    };
    if relay(raw, task) {
        return Ok(None);
    }
    let authority = raw
        .split_once("://")
        .map(|(_, tail)| tail.split(['/', '?', '#']).next().unwrap_or(""));
    if authority.is_none_or(|host| host.is_empty() || host.contains('@'))
        || raw.contains('\\')
        || raw.chars().any(char::is_control)
    {
        return Err(failure());
    }
    let url = Url::parse(raw).map_err(|_| failure())?;
    if url.scheme() != "https"
        || url.host_str() != Some("vidgen.x.ai")
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(failure());
    }
    Ok(Some(url))
}
pub(super) fn proxy_path(versioned: bool, task: &str) -> String {
    let mut url = Url::parse("https://localhost").expect("local origin");
    let mut path = url.path_segments_mut().expect("hierarchical URL");
    if versioned {
        path.push("v1");
    }
    path.push("videos").push(task).push("content");
    drop(path);
    url.path().to_owned()
}
pub(super) fn rewrite(doc: &mut Value, task: &str, path: &str) -> bool {
    let known = video_url(doc).is_some();
    if known {
        doc["video"]["url"] = path.into();
    }
    fn walk(v: &mut Value, id: &str, path: &str) -> bool {
        let mut changed = false;
        match v {
            Value::String(s) if s != path && relay(s, id) => {
                *s = path.into();
                changed = true;
            }
            Value::Object(obj) => {
                for item in obj.values_mut() {
                    changed |= walk(item, id, path);
                }
            }
            Value::Array(arr) => {
                for item in arr {
                    changed |= walk(item, id, path);
                }
            }
            _ => (),
        }
        changed
    }
    walk(doc, task, path) || known
}

pub(super) enum Resource {
    Status,
    Relay,
    Signed(Url),
}
impl Resource {
    pub(super) async fn fetch(
        self,
        g: &Gateway,
        account: &Account,
        key: &str,
        range: Option<&HeaderValue>,
        observer: &Attempt,
    ) -> Result<reqwest::Response> {
        let content = !matches!(self, Self::Status);
        let signed = matches!(&self, Self::Signed(_));
        let public;
        let dest = if let Self::Signed(url) = self {
            public = Destination::public_image(url);
            &public
        } else {
            &account.destination
        };
        let mut url = dest.url.clone();
        if content && !signed {
            url.path_segments_mut()
                .map_err(|_| failure())?
                .push("content");
        }
        let client = g.openai.dispatch.account_client(
            &account.id,
            account.proxy.as_ref(),
            &url,
            dest.addresses().await.map_err(|_| failure())?,
            None,
        )?;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_static(if content { "*/*" } else { "application/json" }),
        );
        if let Some(range) = range {
            headers.insert(header::RANGE, range.clone());
        }
        if !signed {
            headers.insert(
                header::AUTHORIZATION,
                account.token.clone().ok_or_else(failure)?,
            );
            headers.extend(account.overrides.clone());
        }
        let send = client.client.get(url).headers(headers).send();
        let seconds = g.store.8.stream_timing.response_header_timeout;
        let mut response = if seconds == 0 {
            send.await
        } else {
            tokio::time::timeout(Duration::from_secs(seconds), send)
                .await
                .map_err(|_| failure())?
        }
        .map_err(|_| {
            observer.transport_failure(account);
            failure()
        })?;
        let code = response.status();
        if !code.is_success() && !(content && code == StatusCode::RANGE_NOT_SATISFIABLE) {
            if code.is_redirection() || signed {
                return Err(failure().with_upstream_status(code.as_u16()));
            }
            let limit = (512 << 10).max(g.store.8.upstream_diagnostic_bytes());
            let (body, complete) =
                Provider::read_body(&mut response, limit, Duration::from_secs(30)).await;
            let rejection =
                http::rejection::image(g, &response, &body, complete, account, key).await?;
            return Err(rejection.error);
        }
        if !signed
            && crate::accounts::grok_quota::passive::observe(
                &g.store,
                account,
                response.headers(),
                code.as_u16(),
                key,
            )
            .await
            .is_err()
        {
            g.store
                .log_warning("gateway.grok", "Grok quota observation could not be saved");
        }
        Ok(response)
    }
}

pub(super) struct Completion {
    pub g: Gateway,
    pub pricing: super::billing::Pricing,
    pub doc: Value,
    pub task: String,
    pub endpoint: &'static str,
}
impl Completion {
    pub(super) async fn record(self) -> Result<()> {
        self.pricing
            .complete(&self.g, &self.task, &self.doc, self.endpoint)
            .await
    }
}
pub(super) async fn stream(
    response: reqwest::Response,
    account: &Account,
    key: &str,
    done: Completion,
    slots: impl Send + 'static,
) -> Result<Response> {
    let status = response.status();
    let mut headers = HeaderMap::new();
    for name in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
        header::CONTENT_DISPOSITION,
    ] {
        if let Some(v) = response.headers().get(&name)
            && v.to_str()
                .is_ok_and(|s| !account.echoes_credential(s) && !s.contains(key))
        {
            headers.insert(name, v.clone());
        }
    }
    headers
        .entry(header::CONTENT_TYPE)
        .or_insert(HeaderValue::from_static("application/octet-stream"));
    // Hold back one chunk until the next chunk or EOF is known. HTTP peers
    // need not poll the body again after receiving Content-Length bytes.
    let expected = response.content_length();
    let mut response = response;
    let first = response.chunk().await.map_err(|_| failure())?;
    let Some(first) = first else {
        if expected.is_some_and(|n| n != 0) {
            return Err(failure());
        }
        done.record().await?;
        return Ok((status, headers, Body::empty()).into_response());
    };
    let state = Some((response, first, 0u64, done, slots));
    let body = futures_util::stream::try_unfold(state, move |state| async move {
        let Some((mut response, chunk, count, done, slots)) = state else {
            return Ok::<_, std::io::Error>(None);
        };
        let count = count
            .checked_add(chunk.len() as u64)
            .ok_or_else(|| std::io::Error::other("invalid video length"))?;
        let next = response
            .chunk()
            .await
            .map_err(|_| std::io::Error::other("video transfer interrupted"))?;
        let state = if let Some(next) = next {
            Some((response, next, count, done, slots))
        } else {
            if expected.is_some_and(|n| n != count) {
                return Err(std::io::Error::other("incomplete video"));
            }
            done.record()
                .await
                .map_err(|_| std::io::Error::other("video completion unavailable"))?;
            None
        };
        Ok(Some((chunk, state)))
    });
    Ok((status, headers, Body::from_stream(body)).into_response())
}

pub(super) async fn read_status(g: &Gateway, response: &mut reqwest::Response) -> Result<Bytes> {
    tokio::time::timeout(
        Duration::from_secs(120),
        crate::personal_keys::gateway::count::response::read(
            response,
            g.store.8.response_read_limit(),
        ),
    )
    .await
    .map_err(|_| failure())?
    .map(Bytes::from)
}
