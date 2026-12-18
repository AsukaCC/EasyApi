use super::*;
use crate::accounts::oauth_response;
use base64::{Engine, engine::general_purpose::STANDARD};

pub(super) fn payload(model: &str, prompt: &str) -> Value {
    let prompt = match prompt.trim() {
        "" => "A red ball bouncing once on a white floor, short simple motion.",
        s => s,
    };
    json!({"model":model,"prompt":prompt,"duration":6,"aspect_ratio":"16:9","resolution":"480p"})
}

fn poll_url(mut url: Url, id: &str) -> ProbeResult<Url> {
    if id.is_empty() || matches!(id, "." | "..") || id.chars().any(char::is_control) {
        return Err("Invalid Grok video request ID");
    }
    url.path_segments_mut()
        .map_err(|_| "Invalid Grok video status URL")?
        .pop()
        .push(id);
    Ok(url)
}

pub(super) async fn finish(
    session: &Session<'_>,
    created: reqwest::Response,
    wire: reqwest::RequestBuilder,
    secret: &(impl Fn(&str) -> bool + Sync),
) -> ProbeResult<compact::Observation> {
    let limit = session.store.8.response_read_limit();
    let data: Value = oauth_response::read_json(created, limit)
        .await
        .map_err(|e| e.message())?;
    let id = ["request_id", "id"]
        .into_iter()
        .filter_map(|k| data[k].as_str())
        .map(str::trim)
        .find(|v| !v.is_empty())
        .ok_or("Grok video create response missing request_id")?;
    if secret(id) {
        return Err("Upstream response contains credentials");
    }
    let (client, template) = wire.build_split();
    let template = template.map_err(|_| "Failed to create Grok video status request")?;
    let mut url = poll_url(template.url().clone(), id)?;
    session
        .event("content", &format!("video request accepted: {id}\n"))
        .await?;
    session
        .event("status", "Polling video status until done (max ~60s)...")
        .await?;
    let poll = async {
        loop {
            session.check_current().await?;
            let r = client
                .get(url.clone())
                .headers(template.headers().clone())
                .send()
                .await
                .map_err(|_| "Grok video status failed")?;
            let status = r.status();
            if !matches!(status.as_u16(), 200 | 202) {
                return Err("Grok video status request was rejected");
            }
            let body: Value = oauth_response::read_json(r, limit)
                .await
                .map_err(|e| e.message())?;
            let state = body["status"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let progress = body.get("progress").map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string())
            });
            let line = match progress {
                Some(p) => format!("status={state} progress={p}"),
                None => format!("status={state}"),
            };
            if secret(&line) {
                return Err("Upstream response contains credentials");
            }
            session.event("status", &line).await?;
            match state.as_str() {
                "done" | "completed" | "succeeded" | "success" => return Ok(body),
                "failed" | "error" | "canceled" | "cancelled" => {
                    return Err("Grok video generation failed");
                }
                _ => tokio::time::sleep(Duration::from_secs(3)).await,
            }
        }
    };
    let result = match tokio::time::timeout(Duration::from_secs(60), poll).await {
        Ok(s) => s?,
        Err(_) => {
            return Ok(compact::Observation::unavailable(&format!(
                "Grok video still processing after 60s (request_id={id})"
            )));
        }
    };
    session.check_current().await?;
    let published = [
        &result["video"]["url"],
        &result["url"],
        &result["video_url"],
        &result["download_url"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .map(str::trim)
    .find(|u| !u.is_empty());
    let (video, mime) = if let Some(u) = published.filter(|u| {
        u.starts_with("https://") || u.starts_with("http://") || u.starts_with("data:video/")
    }) {
        if secret(u) {
            return Err("Upstream response contains credentials");
        }
        session
            .event("content", &format!("video ready: {u}\n"))
            .await?;
        (u.to_owned(), "video/mp4".into())
    } else {
        session.check_current().await?;
        session
            .event("status", "Downloading video content for preview...")
            .await?;
        url.path_segments_mut()
            .map_err(|_| "Invalid Grok video content URL")?
            .push("content");
        let mut headers = template.headers().clone();
        headers.insert(
            header::ACCEPT,
            header::HeaderValue::from_static("video/*, application/octet-stream, */*"),
        );
        let r = client
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|_| "Grok video content download failed")?;
        if r.status().as_u16() != 200 {
            return Ok(compact::Observation::unavailable(&format!(
                "Grok video content returned {}",
                r.status().as_u16()
            )));
        }
        let mime = r
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "application/octet-stream")
            .unwrap_or("video/mp4")
            .to_owned();
        let bytes = media::preview(r, limit, 64 << 20).await?;
        if secret(&mime) || std::str::from_utf8(&bytes).ok().is_some_and(secret) {
            return Err("Upstream response contains credentials");
        }
        session
            .event(
                "content",
                &format!(
                    "video content downloaded: content-type={mime} bytes={}\n",
                    bytes.len()
                ),
            )
            .await?;
        (
            format!("data:{mime};base64,{}", STANDARD.encode(bytes)),
            mime,
        )
    };
    session
        .output
        .send(json!({"type":"video","video_url":video,"mime_type":mime}))
        .await
        .map_err(|_| "Connection closed")?;
    Ok(compact::Observation::completed())
}
