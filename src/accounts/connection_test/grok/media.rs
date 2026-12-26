use super::*;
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
