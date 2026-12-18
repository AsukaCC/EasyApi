use super::*;
use crate::accounts::oauth_response;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use reqwest::multipart::{Form, Part};

const MEDIA_LIMIT: usize = 8 << 20;
const IMAGE_LIMIT: usize = 4 << 20;

fn decoded<'a>(raw: &'a str, prefix: &str) -> ProbeResult<(&'a str, Vec<u8>)> {
    let raw = raw.trim();
    if raw.len() > MEDIA_LIMIT * 2 {
        return Err("media data URL exceeds size limit");
    }
    let (meta, data) = raw
        .strip_prefix("data:")
        .ok_or("media must be a data: URL (data:<mime>;base64,...)")?
        .split_once(',')
        .ok_or("invalid data URL (missing comma)")?;
    let mut params = meta.split(';');
    let mime = params.next().unwrap_or("").trim();
    if !params.any(|part| part.eq_ignore_ascii_case("base64")) {
        return Err("only base64 data URLs are supported");
    }
    if !mime.to_ascii_lowercase().starts_with(prefix)
        || mime.len() <= prefix.len()
        || !mime[prefix.len()..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-+._".contains(&b))
    {
        return Err("unexpected media type in data URL");
    }
    // Go's MIME decoder accepts embedded CR and LF as well as omitted padding.
    let compact;
    let data = if data.contains(['\r', '\n']) {
        compact = data.replace(['\r', '\n'], "");
        &compact
    } else {
        data
    };
    let bytes = STANDARD
        .decode(data)
        .or_else(|_| STANDARD_NO_PAD.decode(data.trim_end_matches('=')))
        .map_err(|_| "base64 decode failed")?;
    if bytes.is_empty() {
        return Err("decoded media is empty");
    }
    if bytes.len() > MEDIA_LIMIT {
        return Err("media exceeds 8388608 byte limit");
    }
    Ok((mime, bytes))
}

pub(super) fn image_url(raw: &str) -> ProbeResult<String> {
    let (mime, bytes) = decoded(raw, "image/")?;
    if bytes.len() > IMAGE_LIMIT {
        return Err(
            "source image is too large. Please use a smaller image (under ~4 MB) for admin edit tests",
        );
    }
    if let Ok(reader) =
        ::image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format()
        && let Ok((w, h)) = reader.into_dimensions()
        && (w < 8 || h < 8)
    {
        return Err(
            "source image is too small. xAI requires both width and height to be at least 8 pixels",
        );
    }
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

fn silent_wav() -> Vec<u8> {
    // Mono PCM, 400 signed 16-bit samples at 8 kHz.
    let mut out = Vec::with_capacity(844);
    out.extend(b"RIFF");
    out.extend(836_u32.to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(8000_u32.to_le_bytes());
    out.extend(16000_u32.to_le_bytes());
    out.extend(2_u16.to_le_bytes());
    out.extend(16_u16.to_le_bytes());
    out.extend(b"data");
    out.extend(800_u32.to_le_bytes());
    out.resize(844, 0);
    out
}

pub(super) fn audio_form(raw: &str) -> ProbeResult<(Form, Option<String>)> {
    let (name, data, info) = if raw.trim().is_empty() {
        ("probe.wav", silent_wav(), None)
    } else {
        let (mime, data) = decoded(raw, "audio/")?;
        let name = match mime.to_ascii_lowercase().as_str() {
            "audio/mpeg" | "audio/mp3" => "upload.mp3",
            "audio/wav" | "audio/x-wav" | "audio/wave" => "upload.wav",
            "audio/webm" => "upload.webm",
            "audio/ogg" | "audio/opus" => "upload.ogg",
            "audio/mp4" | "audio/m4a" | "audio/x-m4a" => "upload.m4a",
            _ => "upload.bin",
        };
        let info = format!("uploaded audio: mime={mime} bytes={}\n", data.len());
        (name, data, Some(info))
    };
    let part = Part::bytes(data)
        .file_name(name)
        .mime_str("application/octet-stream")
        .map_err(|_| "Failed to build STT multipart body")?;
    Ok((
        Form::new()
            .part("file", part)
            .text("model", "grok-stt")
            .text("language", "en"),
        info,
    ))
}

pub(super) fn tts_payload(prompt: &str, attempt: usize) -> Value {
    let text = match prompt.trim() {
        "" => "Hello from EasySub2api account connectivity test.",
        text => text,
    };
    match attempt {
        0 => json!({"language":"en","text":text,"voice_id":"Ara"}),
        1 => json!({"language":"en","text":text}),
        _ => json!({"language":"English","text":text,"voice_id":"Ara"}),
    }
}

async fn send(out: &Sender<Value>, event: Value) -> ProbeResult<()> {
    out.send(event).await.map_err(|_| "Connection closed")
}

pub(super) async fn preview(
    mut response: reqwest::Response,
    limit: usize,
    cap: usize,
) -> ProbeResult<Vec<u8>> {
    let mut data = Vec::new();
    while data.len() < cap {
        let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Failed to read Grok media response")?
        else {
            break;
        };
        let take = chunk.len().min(cap - data.len());
        if take > limit.saturating_sub(data.len()) {
            return Err("Upstream response too large");
        }
        data.extend_from_slice(&chunk[..take]);
    }
    Ok(data)
}

pub(super) async fn audio(
    response: reqwest::Response,
    limit: usize,
    out: &Sender<Value>,
    secret: &(impl Fn(&str) -> bool + Sync),
) -> ProbeResult<()> {
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("audio/mpeg")
        .split(';')
        .next()
        .unwrap_or("audio/mpeg")
        .trim()
        .to_owned();
    let data = preview(response, limit, 4 << 20).await?;
    if secret(&mime) || secret(&String::from_utf8_lossy(&data)) {
        return Err("Upstream response contains credentials");
    }
    send(out,json!({"type":"content","text":format!("tts ok: content-type={mime} bytes={}\n",data.len())})).await?;
    send(out,json!({"type":"audio","mime_type":mime,"audio_url":format!("data:{mime};base64,{}",STANDARD.encode(data))})).await
}

pub(super) async fn transcript(
    response: reqwest::Response,
    limit: usize,
    out: &Sender<Value>,
    secret: &(impl Fn(&str) -> bool + Sync),
) -> ProbeResult<()> {
    let bytes = oauth_response::read_bytes(response, limit)
        .await
        .map_err(|e| e.message())?;
    let json = serde_json::from_slice::<Value>(&bytes).unwrap_or_default();
    let raw = String::from_utf8_lossy(&bytes);
    let text = json["text"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let content = text.unwrap_or_else(|| raw.trim());
    if secret(content) {
        return Err("Upstream response contains credentials");
    }
    let preview = if text.is_none() && content.len() > 200 {
        format!("{}...", &content[..content.floor_char_boundary(200)])
    } else {
        content.into()
    };
    send(
        out,
        json!({"type":"content","text":format!("stt ok: {preview}\n")}),
    )
    .await
}

pub(super) async fn images(
    response: reqwest::Response,
    limit: usize,
    out: &Sender<Value>,
    secret: &(impl Fn(&str) -> bool + Sync),
) -> ProbeResult<()> {
    let body: Value = oauth_response::read_json(response, limit)
        .await
        .map_err(|e| e.message())?;
    let rows = body["data"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("No images returned from Grok API")?;
    for row in rows {
        let read = |key: &str| row[key].as_str().unwrap_or("").trim();
        let mime = match read("mime_type") {
            "" => "image/jpeg",
            mime => mime,
        };
        let revised = read("revised_prompt");
        let b64 = read("b64_json");
        let url = read("url");
        if [mime, revised, b64, url].into_iter().any(secret) {
            return Err("Upstream response contains credentials");
        }
        if !revised.is_empty() {
            send(out, json!({"type":"content","text":revised})).await?;
        }
        let src = if !b64.is_empty() {
            format!("data:{mime};base64,{b64}")
        } else if !url.is_empty() {
            url.into()
        } else {
            continue;
        };
        send(
            out,
            json!({"type":"image","image_url":src,"mime_type":mime}),
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_rejects_tiny_known_images_and_accepts_unrecognized_codecs() {
        let tiny = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jWZkAAAAASUVORK5CYII=";
        assert!(image_url(tiny).unwrap_err().contains("at least 8 pixels"));
        assert_eq!(
            image_url("data:image/webp;base64,YWI").unwrap(),
            "data:image/webp;base64,YWI="
        );
        assert!(image_url("data:audio/mp3;base64,YWI=").is_err());
        assert!(audio_form("data:audio/ogg;base64,").is_err());
    }
}
