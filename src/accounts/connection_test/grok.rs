use super::*;
mod media;
mod realtime;
mod search;
mod video;
use crate::{
    accounts::{dto::PrivateFields, grok_quota},
    gemini_config::UpstreamPolicy,
};
use chrono::{DateTime, Utc};
use reqwest::Url;
use std::{error::Error as _, time::SystemTime};
use tokio::sync::mpsc::Sender;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Text,
    Search,
    Image { edit: bool },
    Realtime,
    Video,
    Tts,
    Stt,
}

impl Kind {
    fn path(self) -> &'static str {
        match self {
            Self::Text | Self::Search => "responses",
            Self::Image { edit: true } => "images/edits",
            Self::Image { edit: false } => "images/generations",
            Self::Realtime => "realtime",
            Self::Video => "videos/generations",
            Self::Tts => "tts",
            Self::Stt => "stt",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Text => "Grok Responses API",
            Self::Search => "standalone web_search probe",
            Self::Image { .. } => "Grok images API",
            Self::Realtime => "Grok Realtime WS",
            Self::Video => "Grok videos API",
            Self::Tts => "Grok TTS",
            Self::Stt => "Grok STT",
        }
    }
}
type ProbeResult<T> = std::result::Result<T, &'static str>;

fn endpoint(
    kind: Kind,
    base: &str,
    default: &str,
    oauth: bool,
    policy: &UpstreamPolicy,
) -> Option<Url> {
    let surface = match kind {
        Kind::Text | Kind::Search => Surface::Text,
        Kind::Realtime | Kind::Tts | Kind::Stt => Surface::Voice,
        _ => Surface::Media,
    };
    endpoint_path(surface, kind.path(), base, default, oauth, policy)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Text,
    Media,
    Voice,
}

fn endpoint_path(
    surface: Surface,
    suffix: &str,
    base: &str,
    default: &str,
    oauth: bool,
    policy: &UpstreamPolicy,
) -> Option<Url> {
    let media = surface != Surface::Text;
    let voice = surface == Surface::Voice;
    let default = if media {
        "https://api.x.ai/v1"
    } else {
        default
    };
    let parsed = Url::parse(base).ok().filter(|u| {
        u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
    });
    let mut url = match parsed {
        Some(url) => url,
        None if base.is_empty() || oauth => Url::parse(default).ok()?,
        None => return None,
    };
    if media && url.host_str() == Some("cli-chat-proxy.grok.com") && (oauth || voice) {
        url = Url::parse("https://api.x.ai/v1").ok()?;
    }
    let host = url.host_str()?;
    let official =
        matches!(host, "api.x.ai" | "cli-chat-proxy.grok.com") || host.ends_with(".api.x.ai");
    if !(official && oauth && url.scheme() == "https" && url.port().is_none()) {
        url = policy.validated_base(url.as_str())?;
    }
    let path = url.path().trim_end_matches('/');
    if official && !matches!(path, "" | "/v1") {
        return None;
    }
    url.set_path(&format!(
        "{}/{}",
        if path.is_empty() && (!voice || (official && oauth)) {
            "/v1"
        } else {
            path
        },
        suffix
    ));
    Some(url)
}

pub(in crate::accounts) fn media_endpoint(
    base: &str,
    oauth: bool,
    path: &str,
    policy: &UpstreamPolicy,
) -> Option<Url> {
    // An explicitly configured malformed relay must fail before choosing a credential recipient.
    if !base.is_empty() {
        let url = Url::parse(base).ok()?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
    }
    if path == "/custom-voices" {
        return endpoint_path(Surface::Voice, "custom-voices", base, "", oauth, policy);
    }
    let kind = match path {
        "/images/edits" => Kind::Image { edit: true },
        "/images/generations" => Kind::Image { edit: false },
        "/videos/generations" | "/videos/edits" | "/videos/extensions" => Kind::Video,
        _ => return None,
    };
    let mut url = endpoint(kind, base, "", oauth, policy)?;
    if kind == Kind::Video {
        url.path_segments_mut()
            .ok()?
            .pop()
            .push(path.rsplit('/').next()?);
    }
    Some(url)
}

pub(in crate::accounts) fn api_key_endpoint(base: &str, policy: &UpstreamPolicy) -> Option<Url> {
    endpoint(Kind::Text, base, "https://api.x.ai", false, policy)
}

pub(in crate::accounts) fn responses_endpoint(
    base: &str,
    default: &str,
    policy: &UpstreamPolicy,
) -> Option<Url> {
    endpoint(Kind::Text, base, default, true, policy)
}

pub(super) fn mode_model(fields: &PrivateFields, request: &Input) -> ProbeResult<(Kind, String)> {
    let mode = request.mode.trim().to_ascii_lowercase();
    match mode.as_str() {
        "search" => return Ok((Kind::Search, "grok-web-search".into())),
        "tts" => return Ok((Kind::Tts, "grok-voice-tts".into())),
        "stt" => return Ok((Kind::Stt, "grok-voice-stt".into())),
        _ => {}
    }
    let model = match request.model_id.trim() {
        "" if mode == "realtime" => "grok-voice-latest",
        "" if mode == "video" => "grok-imagine-video",
        "" if mode == "image" => "grok-imagine-image",
        "" => "grok-4.5",
        model => model,
    };
    let mapped = mapped_model(fields, model);
    let model = mapped
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(model);
    if mode == "realtime" {
        return Ok((Kind::Realtime, model.into()));
    }
    let lower = model.to_ascii_lowercase();
    let image = matches!(lower.as_str(), "grok-imagine" | "grok-imagine-edit")
        || lower.starts_with("grok-imagine-image");
    if mode == "image" || (!matches!(mode.as_str(), "text" | "video") && image) {
        let model = if model == "grok-imagine" {
            "grok-imagine-image-quality"
        } else {
            model
        };
        return Ok((
            Kind::Image {
                edit: !request.image_data_url.trim().is_empty(),
            },
            model.into(),
        ));
    }
    if mode == "video"
        || mode != "text"
            && (lower.starts_with("grok-imagine-video") || lower.starts_with("grok-video"))
    {
        return Ok((Kind::Video, model.into()));
    }
    Ok((Kind::Text, model.into()))
}

pub(super) fn build(
    kind: &str,
    fields: &PrivateFields,
    request: &Input,
    default: &str,
    policy: &UpstreamPolicy,
) -> std::result::Result<ProbeRequest, &'static str> {
    let (mode, model) = mode_model(fields, request)?;
    let value = |key| {
        fields
            .credentials
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    };
    let oauth = kind == "oauth";
    let key = if oauth {
        if value("refresh_token").is_empty() {
            return Err("grok oauth refresh token is missing");
        }
        let expires = crate::accounts::refresh::grok::expiry(&fields.credentials);
        if expires.is_none_or(|t| t <= DateTime::<Utc>::from(SystemTime::now()))
            || value("access_token").is_empty()
        {
            return Err("Failed to get Grok access token");
        }
        value("access_token")
    } else {
        if value("api_key").is_empty() {
            return Err("grok api key is missing");
        }
        value("api_key")
    };
    let url =
        endpoint(mode, value("base_url"), default, oauth, policy).ok_or("Invalid Grok base URL")?;
    let mut bearer = header::HeaderValue::from_str(&format!("Bearer {key}"))
        .map_err(|_| "Invalid Grok authorization")?;
    bearer.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, bearer);
    if mode != Kind::Stt {
        headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );
    }
    headers.insert(
        header::ACCEPT,
        header::HeaderValue::from_static(match mode {
            Kind::Text => "application/json, text/event-stream",
            Kind::Tts => "audio/*, application/json, */*",
            _ => "application/json",
        }),
    );
    headers.insert(
        header::USER_AGENT,
        header::HeaderValue::from_static(concat!("EasyApi/", env!("CARGO_PKG_VERSION"))),
    );
    headers.extend(header_overrides::effective(&fields.credentials));
    let payload = match mode {
        Kind::Search => search::payload(&request.prompt),
        Kind::Text => json!({"model":model,"input":"hi","stream":true}),
        Kind::Image { .. } => {
            json!({"model":model,"prompt":image::prompt(&request.prompt),"n":1,"response_format":"b64_json"})
        }
        Kind::Video => video::payload(&model, &request.prompt),
        Kind::Realtime | Kind::Tts | Kind::Stt => Value::Null,
    };
    Ok(ProbeRequest {
        mode: Mode::Grok(mode),
        model,
        url,
        headers,
        payload,
    })
}

pub(super) struct Session<'a> {
    pub store: &'a Store,
    pub who: &'a super::ProbeActor,
    pub id: &'a str,
    pub account: &'a mut repo::Account,
    pub output: &'a Sender<Value>,
}

impl Session<'_> {
    async fn event(&self, kind: &str, text: &str) -> ProbeResult<()> {
        self.output
            .send(json!({"type":kind,"text":text}))
            .await
            .map_err(|_| "Connection closed")
    }

    async fn check_current(&self) -> ProbeResult<()> {
        let mut tx = self
            .store
            .0
            .begin()
            .await
            .map_err(|_| "Failed to read account")?;
        self.who
            .authorize(&mut tx, self.id)
            .await
            .map_err(|_| "Account authorization changed")?;
        if repo::load(&mut tx, self.id)
            .await
            .map_err(|_| "Failed to read account")?
            .as_ref()
            != Some(self.account)
        {
            return Err("Account changed during connection test");
        }
        Ok(())
    }

    pub(super) async fn run(
        &mut self,
        kind: Kind,
        model: &str,
        input: &Input,
        payload: &Value,
        wire: reqwest::RequestBuilder,
        echoes_secret: &(impl Fn(&str) -> bool + Sync),
    ) -> ProbeResult<compact::Observation> {
        let mut body = payload.clone();
        match kind {
            Kind::Image { edit } => {
                self.event(
                    "status",
                    if edit {
                        "Calling Grok /v1/images/edits with uploaded source image..."
                    } else {
                        "Calling Grok /v1/images/generations..."
                    },
                )
                .await?;
                if edit {
                    let url = media::image_url(&input.image_data_url)?;
                    self.event(
                        "content",
                        &format!("source image ready ({} chars data URL)\n", url.len()),
                    )
                    .await?;
                    body["image"] = json!({"url":url,"type":"image_url"});
                }
            }
            Kind::Realtime => return realtime::probe(self, wire, model, echoes_secret).await,
            Kind::Video => {
                self.event("status", "Calling Grok /v1/videos/generations...")
                    .await?;
                if !input.image_data_url.trim().is_empty() {
                    body["image"] =
                        json!({"url":media::image_url(&input.image_data_url)?,"type":"image_url"});
                    self.event("content", "using uploaded first-frame / reference image\n")
                        .await?;
                }
            }
            Kind::Search => {
                self.event(
                    "status",
                    "Calling standalone web_search probe (same as gateway /v1/web_search)...",
                )
                .await?
            }
            Kind::Tts => {
                self.event("status", "Calling standalone /v1/tts...")
                    .await?
            }
            Kind::Text | Kind::Stt => {}
        }
        let json = body.to_string();
        let mut attempt = 0;
        loop {
            if attempt > 0 {
                self.check_current().await?;
            }
            let req = wire.try_clone().ok_or("Failed to create Grok request")?;
            let req = match kind {
                Kind::Stt => {
                    let (form, info) = media::audio_form(&input.audio_data_url)?;
                    self.event(
                        "status",
                        if info.is_some() {
                            "Calling standalone /v1/stt with uploaded audio..."
                        } else {
                            "Calling standalone /v1/stt with a synthetic silent WAV..."
                        },
                    )
                    .await?;
                    if let Some(line) = info {
                        self.event("content", &line).await?;
                    }
                    req.multipart(form)
                }
                Kind::Tts => req.body(media::tts_payload(&input.prompt, attempt).to_string()),
                _ => req.body(json.clone()),
            };
            let response = match req.send().await {
                Ok(response) => response,
                Err(error)
                    if matches!(kind, Kind::Image { .. }) && attempt == 0 && transient(&error) =>
                {
                    self.event(
                        "status",
                        "Retrying Grok image request after transport error...",
                    )
                    .await?;
                    attempt += 1;
                    continue;
                }
                Err(_) => return Err("Grok request failed"),
            };
            let status = response.status();
            let quota_model = match kind {
                Kind::Text => model,
                Kind::Search => search::MODEL,
                _ => "",
            };
            let mut observation = grok_quota::Report::read(
                response.headers(),
                status.as_u16(),
                DateTime::<Utc>::from(SystemTime::now()).timestamp(),
                quota_model,
                echoes_secret,
            );
            let limit = self.store.8.response_read_limit();
            let reply = if status.as_u16() == 200
                || kind == Kind::Video && matches!(status.as_u16(), 201 | 202)
            {
                Ok(response)
            } else {
                let bytes =
                    crate::accounts::oauth_response::read_bytes(response, limit.min(2 << 20))
                        .await
                        .unwrap_or_default();
                let raw = String::from_utf8_lossy(&bytes);
                observation.classify_failure(&raw);
                let parsed = serde_json::from_slice::<Value>(&bytes).unwrap_or_default();
                let detail = if echoes_secret(&raw) || echoes_secret(&parsed.to_string()) {
                    String::new()
                } else {
                    let message = parsed["error"]["message"]
                        .as_str()
                        .or(parsed["message"].as_str())
                        .or(parsed["error"].as_str())
                        .unwrap_or(&raw);
                    if echoes_secret(message) {
                        String::new()
                    } else {
                        crate::monitor_sample(message)
                    }
                };
                let mut message =
                    format!("{} returned {}: {detail}", kind.label(), status.as_u16());
                if kind == (Kind::Image { edit: true })
                    && (detail.to_lowercase().contains("too small")
                        || detail.contains("at least 8"))
                {
                    message.push_str(" — upload a source image with both width and height ≥ 8 px.");
                }
                Err(message)
            };
            if !repo::observe_grok(self.store, self.who, self.id, self.account, &observation)
                .await
                .map_err(|_| "Failed to save account test result")?
            {
                return Err("Account changed during connection test");
            }
            let response = match reply {
                Ok(response) => response,
                Err(_) if kind == Kind::Tts && status.is_client_error() && attempt < 2 => {
                    attempt += 1;
                    continue;
                }
                Err(message) => return Ok(compact::Observation::unavailable(&message)),
            };
            if !matches!(kind, Kind::Text | Kind::Search) {
                self.check_current().await?;
            }
            match kind {
                Kind::Text => {
                    text::forward(
                        Mode::Responses,
                        response,
                        self.output,
                        2 << 20,
                        echoes_secret,
                        &mut crate::system_tests::Meter::default(),
                    )
                    .await?
                }
                Kind::Search => {
                    search::forward(response, &input.prompt, limit, self.output, echoes_secret)
                        .await?
                }
                Kind::Image { .. } => {
                    media::images(response, limit, self.output, echoes_secret).await?
                }
                Kind::Realtime => unreachable!("realtime uses its own handshake"),
                Kind::Video => return video::finish(self, response, wire, echoes_secret).await,
                Kind::Tts => media::audio(response, limit, self.output, echoes_secret).await?,
                Kind::Stt => media::transcript(response, limit, self.output, echoes_secret).await?,
            }
            return Ok(compact::Observation::completed());
        }
    }
}

fn transient(error: &reqwest::Error) -> bool {
    let mut cause = error.source();
    while let Some(err) = cause {
        if let Some(io) = err.downcast_ref::<std::io::Error>()
            && matches!(
                io.kind(),
                std::io::ErrorKind::UnexpectedEof
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::BrokenPipe
                    | std::io::ErrorKind::TimedOut
            )
        {
            return true;
        }
        let msg = err.to_string().to_ascii_lowercase();
        if msg.contains("unexpected eof")
            || msg.contains("connection closed before message completed")
            || msg.contains("timeout awaiting response")
        {
            return true;
        }
        cause = err.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_mode_uses_mapped_model_and_account_pin_without_routing_media_implicitly() {
        let policy: UpstreamPolicy =
            serde_yaml_ng::from_str("enabled: true\nupstream_hosts: [relay.example.test]").unwrap();
        let fields:PrivateFields=serde_json::from_value(json!({"credentials":{
            "api_key":"synthetic","base_url":"https://relay.example.test/custom","model_mapping":{"chosen":"grok-imagine-video"}
        }})).unwrap();
        let mut input = Input {
            model_id: "chosen".into(),
            prompt: "ignored".into(),
            ..Default::default()
        };
        assert!(matches!(
            build("apikey", &fields, &input, "https://api.x.ai/v1", &policy)
                .unwrap()
                .mode,
            Mode::Grok(Kind::Video)
        ));
        input.mode = "text".into();
        let p = build("apikey", &fields, &input, "https://api.x.ai/v1", &policy).unwrap();
        assert_eq!(
            p.url.as_str(),
            "https://relay.example.test/custom/responses"
        );
        assert_eq!(
            p.payload,
            json!({"model":"grok-imagine-video","input":"hi","stream":true})
        );
        assert!(p.headers[header::AUTHORIZATION].is_sensitive());
        assert!(
            endpoint(
                Kind::Text,
                "https://other.example.test/v1",
                "",
                true,
                &policy
            )
            .is_none()
        );
        assert!(endpoint(Kind::Text, "https://api.x.ai/wrong", "", true, &policy).is_none());
        assert_eq!(
            endpoint(
                Kind::Text,
                "",
                "https://us-east-1.api.x.ai/v1",
                true,
                &policy
            )
            .unwrap()
            .as_str(),
            "https://us-east-1.api.x.ai/v1/responses"
        );
    }
}
