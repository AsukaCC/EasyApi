use super::{Endpoint, ImageRequest, NATIVE_OPTIONS, WireBody, valid_svg};
use axum::{body::Bytes, http::HeaderMap};
use futures_util::stream;
use multer::{Constraints, Multipart, SizeLimit};
use std::io::Write;

const PART_LIMIT: u64 = 50 << 20;

pub(super) struct Part {
    headers: HeaderMap,
    pub(super) data: Bytes,
    pub(super) control: Option<String>,
    pub(super) audit_role: Option<&'static str>,
}

fn read_error(error: multer::Error) -> String {
    match error {
        multer::Error::FieldSizeExceeded { field_name, .. } => {
            // An arbitrary form name can contain user data. Only echo recognized names.
            let name = field_name
                .as_deref()
                .filter(|n| matches!(*n, "image" | "mask" | "markup" | "model" | "prompt"));
            name.map_or_else(
                || "multipart field exceeds the 50 MB per-part limit".into(),
                |name| format!("multipart field {name:?} exceeds the 50 MB per-part limit"),
            )
        }
        _ => "failed to read multipart image request".into(),
    }
}

pub(super) async fn read(
    req: &mut ImageRequest,
    body: Bytes,
    boundary: String,
) -> Result<Vec<Part>, String> {
    let body = stream::once(async move { Ok::<_, std::io::Error>(body) });
    let constraints = if req.grok {
        Constraints::new()
    } else {
        Constraints::new().size_limit(SizeLimit::new().per_field(PART_LIMIT))
    };
    let mut form = Multipart::with_constraints(body, boundary, constraints);
    let mut parts = Vec::new();
    let mut image = false;
    while let Some(field) = form.next_field().await.map_err(read_error)? {
        let name = field.name().unwrap_or_default().trim().to_owned();
        let file = field.file_name().is_some_and(|s| !s.trim().is_empty());
        let mut headers = field.headers().clone();
        let mut data = field.bytes().await.map_err(read_error)?;
        if headers
            .get("content-transfer-encoding")
            .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"quoted-printable"))
        {
            data = quoted_printable::decode(data, quoted_printable::ParseMode::Robust)
                .map_err(|_| "invalid quoted-printable multipart field")?
                .into();
            headers.remove("content-transfer-encoding");
        }
        if file {
            image |= name == "image" || name.starts_with("image[");
            req.mask |= name == "mask" && !data.is_empty();
            req.native_options |= name == "markup" && !data.is_empty();
        } else if req.grok {
            let text = String::from_utf8_lossy(&data);
            let value = text.trim();
            match name.as_str() {
                "model" => req.model = value.into(),
                "size" => req.size = value.into(),
                "prompt" => req.prompt = value.into(),
                "n" => {
                    if let Ok(n) = value.parse::<i64>() {
                        req.count = n.max(1) as u64;
                    }
                }
                _ => (),
            }
        } else {
            read_control(req, &name, &data)?;
        }
        let audit_role = match name.as_str() {
            "mask" | "markup" if file && (!data.is_empty() || req.grok) => {
                Some(if name == "mask" { "mask" } else { "markup" })
            }
            name if file && (name == "image" || name.starts_with("image[")) => Some("image"),
            _ => None,
        };
        parts.push(Part {
            audit_role,
            control: (!file).then_some(name),
            headers,
            data,
        });
    }
    if !req.grok && req.endpoint == Endpoint::Edits && !image {
        return Err("image file is required".into());
    }
    Ok(parts)
}

fn read_control(req: &mut ImageRequest, name: &str, data: &Bytes) -> Result<(), String> {
    let text = || String::from_utf8_lossy(data);
    match name {
        "model" => req.model = text().trim().into(),
        "size" => req.size = text().trim().into(),
        "prompt" => req.prompt = text().trim().into(),
        "response_format" => req.response_format = text().trim().to_ascii_lowercase(),
        "stream" => {
            req.stream = match text().trim() {
                "1" | "t" | "T" | "TRUE" | "true" | "True" => true,
                "0" | "f" | "F" | "FALSE" | "false" | "False" => false,
                _ => return Err("invalid stream field value".into()),
            }
        }
        "n" => {
            req.count = text()
                .trim()
                .parse::<i64>()
                .ok()
                .filter(|&n| n > 0)
                .ok_or("n must be a positive integer")? as u64;
        }
        "output_compression" | "partial_images" | "frame_count" | "frame_duration_ms" => {
            text()
                .trim()
                .parse::<i64>()
                .map_err(|_| format!("invalid {name} field value"))?;
            req.native_options = true;
        }
        "svg" => {
            if !serde_json::from_slice(data).is_ok_and(|v| valid_svg(&v)) {
                return Err("invalid svg field value".into());
            }
            req.native_options = true;
        }
        _ => {
            if NATIVE_OPTIONS.contains(&name) && name != "markup"
                || NATIVE_OPTIONS.contains(&name.to_ascii_lowercase().as_str())
                    && !text().trim().is_empty()
            {
                req.native_options = true;
            }
        }
    }
    Ok(())
}

pub(super) fn rewrite(parts: &[Part], mapped: Option<&str>) -> WireBody {
    let boundary = uuid::Uuid::new_v4().simple().to_string();
    let mut bytes = Vec::new();
    let mut written = false;
    for part in parts {
        write!(bytes, "--{boundary}\r\n").expect("write to Vec");
        for (key, value) in &part.headers {
            bytes.extend_from_slice(key.as_str().as_bytes());
            bytes.extend_from_slice(b": ");
            bytes.extend_from_slice(value.as_bytes());
            bytes.extend_from_slice(b"\r\n");
        }
        bytes.extend_from_slice(b"\r\n");
        if let Some(mapped) = mapped
            && part.control.as_deref() == Some("model")
        {
            bytes.extend_from_slice(mapped.as_bytes());
            written = true;
        } else {
            bytes.extend_from_slice(&part.data);
        }
        bytes.extend_from_slice(b"\r\n");
    }
    if let Some(mapped) = mapped
        && !written
    {
        write!(
            bytes,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{mapped}\r\n"
        )
        .expect("write to Vec");
    }
    write!(bytes, "--{boundary}--\r\n").expect("write to Vec");
    WireBody {
        content_type: format!("multipart/form-data; boundary={boundary}"),
        bytes: bytes.into(),
    }
}

impl Part {
    pub(super) fn upload_media(&self) -> Option<super::moderation::Media<'_>> {
        if self.data.is_empty() {
            return None;
        }
        let data = &self.data;
        let mime = self
            .headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .or_else(|| {
                if data.starts_with(b"\x89PNG\r\n\x1a\n") {
                    Some("image/png")
                } else if data.starts_with(b"\xff\xd8\xff") {
                    Some("image/jpeg")
                } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
                    Some("image/gif")
                } else if data.starts_with(b"RIFF") && data.get(8..15) == Some(b"WEBPVP8") {
                    Some("image/webp")
                } else if data.starts_with(b"BM") {
                    Some("image/bmp")
                } else if data.starts_with(b"\0\0\x01\0") || data.starts_with(b"\0\0\x02\0") {
                    Some("image/x-icon")
                } else {
                    None
                }
            })
            .unwrap_or("application/octet-stream");
        Some(super::moderation::Media::Upload(mime, data))
    }

    pub(super) fn audit_media(&self) -> Option<super::moderation::Media<'_>> {
        self.upload_media().filter(|m| matches!(m, super::moderation::Media::Upload(mime, _) if mime.get(..6).is_some_and(|s| s.eq_ignore_ascii_case("image/"))))
    }
}
