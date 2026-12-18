use super::*;
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        protocol::{Role, WebSocketConfig},
    },
};

pub(super) async fn probe(
    session: &Session<'_>,
    wire: reqwest::RequestBuilder,
    model: &str,
    secret: &(impl Fn(&str) -> bool + Sync),
) -> ProbeResult<compact::Observation> {
    let (client, template) = wire.build_split();
    let template = template.map_err(|_| "Invalid Grok Realtime URL")?;
    let mut url = template.url().clone();
    url.query_pairs_mut().append_pair("model", model);
    let mut public = url.clone();
    public
        .set_scheme(if url.scheme() == "https" { "wss" } else { "ws" })
        .map_err(|_| "Invalid Grok Realtime URL scheme")?;
    session
        .event(
            "status",
            "Dialing standalone wss /v1/realtime (connectivity probe)...",
        )
        .await?;
    if !secret(public.as_str()) {
        session
            .event("content", &format!("realtime target: {public}\n"))
            .await?;
    }
    // Use the resolved HTTP client so the handshake also uses the selected account proxy.
    let dial = async {
        let mut headers = template.headers().clone();
        let expected = crate::accounts::ws_handshake::offer(&mut headers)?;
        let response = client
            .get(url)
            .version(axum::http::Version::HTTP_11)
            .headers(headers)
            .send()
            .await
            .map_err(|_| "Grok Realtime WS dial failed")?;
        if response.status().as_u16() != 101 {
            let status = response.status().as_u16();
            let bytes = crate::accounts::oauth_response::read_bytes(response, 65536)
                .await
                .unwrap_or_default();
            let raw = String::from_utf8_lossy(&bytes);
            let detail = if secret(&raw) {
                String::new()
            } else {
                crate::monitor_sample(&raw)
            };
            return Ok(Err(format!(
                "Grok Realtime WS handshake failed (HTTP {status}): {detail}"
            )));
        }
        if !crate::accounts::ws_handshake::accepted(response.headers(), &expected) {
            return Err("Invalid Grok Realtime WS handshake");
        }
        Ok(Ok(response
            .upgrade()
            .await
            .map_err(|_| "Grok Realtime WS upgrade failed")?))
    };
    let socket = match tokio::time::timeout(Duration::from_secs(12), dial)
        .await
        .map_err(|_| "Grok Realtime WS dial timed out")??
    {
        Ok(socket) => socket,
        Err(message) => return Ok(compact::Observation::unavailable(&message)),
    };
    session.check_current().await?;
    let cap = session.store.8.response_read_limit().min(2 << 20);
    let config = WebSocketConfig::default()
        .max_frame_size(Some(cap))
        .max_message_size(Some(cap));
    let mut ws = WebSocketStream::from_raw_socket(socket, Role::Client, Some(config)).await;
    session
        .event("content", "realtime ws handshake ok\n")
        .await?;
    let read = async {
        while let Some(Ok(frame)) = ws.next().await {
            match frame {
                Message::Text(_) | Message::Binary(_) => return Some(frame.into_data()),
                Message::Close(_) => break,
                _ => {}
            }
        }
        None
    };
    let frame = tokio::time::timeout(Duration::from_secs(3), read)
        .await
        .ok()
        .flatten();
    if let Some(frame) = frame.filter(|f| !f.is_empty()) {
        let raw = String::from_utf8_lossy(&frame);
        let payload = serde_json::from_slice::<Value>(&frame).unwrap_or_default();
        let event = payload["type"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("unknown");
        let raw = raw.trim();
        if secret(raw) || secret(event) {
            return Err("Upstream response contains credentials");
        }
        let clipped = if raw.len() > 240 {
            format!("{}...", &raw[..raw.floor_char_boundary(240)])
        } else {
            raw.into()
        };
        session
            .event(
                "content",
                &format!("realtime first event: type={event} payload={clipped}\n"),
            )
            .await?;
    } else {
        session
            .event(
                "content",
                "realtime handshake succeeded (no server event within 3s; still connectivity OK)\n",
            )
            .await?;
    }
    Ok(compact::Observation::completed())
}
