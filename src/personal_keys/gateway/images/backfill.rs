//! Optional URL-to-b64_json conversion. One failed asset leaves that item usable by URL.
use super::{Account, Gateway};
use crate::accounts::openai_ws::Destination;
use axum::body::{Body, Bytes};
use axum::http::{StatusCode, header};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, stream};
use serde_json::Value;
use std::time::Duration;

const MAX_DOWNLOAD: usize = 20 << 20;
const ACCEPT: &str = "image/*,*/*;q=0.8";

fn inline(url: &str) -> Option<String> {
    let (_, payload) = url.split_once(',')?;
    let payload = payload.trim();
    // The fixed version derives padding from the original length, then strips
    // existing '='. Preserve its success/failure behavior for old responses.
    let mut encoded = payload.trim_end_matches('=').to_owned();
    encoded.extend(std::iter::repeat_n('=', (4 - payload.len() % 4) % 4));
    if encoded.is_empty() {
        return None;
    }
    let checked = encoded.replace(['\r', '\n'], "");
    STANDARD.decode(checked).ok()?;
    Some(encoded)
}

fn raster(data: &[u8]) -> bool {
    data.starts_with(b"\x89PNG\r\n\x1a\n")
        || data.starts_with(b"\xff\xd8\xff")
        || data.starts_with(b"GIF89a")
        || data.starts_with(b"GIF87a")
        || data.starts_with(b"RIFF") && data.get(8..15) == Some(b"WEBPVP8")
}

async fn download(g: &Gateway, account: &Account, url: &str) -> Option<String> {
    let policy = &g.store.8.url_allowlist;
    let mut url = policy.validated_base(url)?;
    for _ in 0..10 {
        url.set_fragment(None);
        let dest = Destination::public_image(url);
        let addresses = dest.addresses().await.ok()?;
        let mut response = if let Some(proxy) = &account.proxy {
            let mut response = None;
            for address in addresses {
                response = proxy.public_image_get(&dest.url, address).await;
                if response.is_some() {
                    break;
                }
            }
            response?
        } else {
            let client = g.openai
                .dispatch
                .account_client(&account.id, None, &dest.url, addresses, None)
                .ok()?;
            client
                .client
                .get(dest.url.clone())
                .header(header::ACCEPT, ACCEPT)
                .send()
                .await
                .ok()?
        };
        if matches!(
            response.status(),
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        ) {
            let next = dest
                .url
                .join(response.headers().get(header::LOCATION)?.to_str().ok()?)
                .ok()?;
            // A redirect may name a CDN, subject to the same public-IP check.
            if !matches!(next.scheme(), "http" | "https")
                || !next.username().is_empty()
                || next.password().is_some()
            {
                return None;
            }
            url = next;
            continue;
        }
        if !response.status().is_success()
            || response
                .content_length()
                .is_some_and(|len| len > MAX_DOWNLOAD as u64)
        {
            return None;
        }
        let body = super::super::count::response::read(&mut response, MAX_DOWNLOAD)
            .await
            .ok()?;
        return raster(&body).then(|| STANDARD.encode(body));
    }
    None
}

fn missing(item: &Value) -> Option<&str> {
    if item
        .get("b64_json")
        .is_some_and(|v| !v.is_null() && v.as_str().is_none_or(|s| !s.trim().is_empty()))
    {
        return None;
    }
    item["url"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(super) fn needed(reply: &Value) -> bool {
    reply["data"]
        .as_array()
        .is_some_and(|items| items.iter().any(|v| missing(v).is_some()))
}

// Send a normal JSON object incrementally. A large album retains at most one
// downloaded image and one encoded item beyond the original upstream reply.
pub(super) fn body(
    g: Gateway,
    account: Account,
    mut reply: Value,
    slots: impl Send + 'static,
) -> super::Result<Body> {
    let Some(Value::Array(items)) = reply.as_object_mut().and_then(|obj| obj.remove("data")) else {
        return Err(super::upstream_error());
    };
    let mut prefix = serde_json::to_vec(&reply)?;
    prefix.pop(); // closing brace of the top-level object
    if prefix.len() > 1 {
        prefix.push(b',');
    }
    prefix.extend_from_slice(br#""data":["#);
    let items = stream::unfold(
        (g, account, slots, items.into_iter().enumerate()),
        |(g, account, slots, mut items)| async move {
            let (index, mut item) = items.next()?;
            if let Some(url) = missing(&item) {
                let encoded = if url
                    .get(..5)
                    .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
                {
                    inline(url)
                } else {
                    tokio::time::timeout(Duration::from_secs(60), download(&g, &account, url))
                        .await
                        .ok()
                        .flatten()
                };
                if let Some(encoded) = encoded {
                    item["b64_json"] = encoded.into();
                }
            }
            let mut bytes = Vec::new();
            if index > 0 {
                bytes.push(b',');
            }
            let part = serde_json::to_writer(&mut bytes, &item).map(|()| Bytes::from(bytes));
            Some((part, (g, account, slots, items)))
        },
    );
    let end = stream::once(async { Ok(Bytes::from_static(b"]}")) });
    Ok(Body::from_stream(
        stream::once(async move { Ok(Bytes::from(prefix)) })
            .chain(items)
            .chain(end),
    ))
}
