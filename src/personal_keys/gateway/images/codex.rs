//! Normalize a completed native Codex Images response before posting its receipt.
use super::{ImageOutput, ImageRequest, Result, upstream_error};
use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
    read::DecoderReader,
};
use serde_json::Value;
use std::io::{Cursor, Read};

pub(super) fn dimensions(encoded: &str) -> Option<String> {
    let mut text = encoded.trim();
    if text
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
    {
        text = text.split_once(',')?.1.trim();
    }
    for engine in [&STANDARD, &STANDARD_NO_PAD] {
        let mut bytes = Vec::new();
        // The size probe reads only the image header, never a decoded raster.
        let mut input = DecoderReader::new(text.as_bytes(), engine).take(1 << 20);
        if input.read_to_end(&mut bytes).is_err() {
            continue;
        }
        let size = webp_size(&bytes).or_else(|| {
            image::ImageReader::new(Cursor::new(bytes))
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()
        });
        if let Some((w, h)) = size.filter(|&(w, h)| w > 0 && h > 0) {
            return Some(format!("{w}x{h}"));
        }
    }
    None
}

fn webp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WEBP" {
        return None;
    }
    let le24 = |s: &[u8]| u32::from_le_bytes([s[0], s[1], s[2], 0]);
    match bytes.get(12..16)? {
        b"VP8X" => Some((1 + le24(bytes.get(24..27)?), 1 + le24(bytes.get(27..30)?))),
        b"VP8L" if bytes.get(20) == Some(&0x2f) => {
            let bits = u32::from_le_bytes(bytes.get(21..25)?.try_into().ok()?);
            Some((1 + (bits & 0x3fff), 1 + ((bits >> 14) & 0x3fff)))
        }
        b"VP8 " if bytes.get(23..26) == Some(b"\x9d\x01\x2a") => {
            let read = |s: &[u8]| u32::from(u16::from_le_bytes([s[0], s[1]]) & 0x3fff);
            Some((read(bytes.get(26..28)?), read(bytes.get(28..30)?)))
        }
        _ => None,
    }
}

pub(super) fn mime(format: &str) -> &str {
    match format.trim().to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ if format.contains('/') => format,
        _ => "image/png",
    }
}

pub(super) fn normalize(
    reply: &mut Value,
    request: &ImageRequest,
    requested_format: &str,
) -> Result<ImageOutput> {
    let root_size = reply["size"].as_str().unwrap_or("").to_owned();
    let root_format = reply["output_format"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(requested_format)
        .to_owned();
    let mut sizes = Vec::new();
    let mut first_size = None;
    for (index, item) in reply
        .get_mut("data")
        .and_then(Value::as_array_mut)
        .ok_or_else(upstream_error)?
        .iter_mut()
        .enumerate()
    {
        if !item.is_object() {
            continue;
        }
        item["model"] = request.model.clone().into();
        let Some(encoded) = item["b64_json"].as_str().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let measured = dimensions(encoded);
        if request.response_format == "url" {
            let format = item["output_format"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&root_format);
            let mime = mime(format);
            item["url"] = format!("data:{mime};base64,{encoded}").into();
            item.as_object_mut().unwrap().remove("b64_json");
        }
        if let Some(size) = measured {
            if index == 0 {
                first_size = Some(size.clone());
            }
            item["size"] = size.into();
        }
        sizes.push(
            item["size"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&root_size)
                .to_owned(),
        );
    }
    if sizes.is_empty() {
        return Err(upstream_error());
    }
    if let Some(size) = first_size {
        reply["size"] = size.into();
    }
    Ok(ImageOutput::from_completed_sizes(sizes, &request.size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_request::{Endpoint, output::Tier};
    use base64::Engine;
    use serde_json::json;

    #[test]
    fn edits_use_supported_options_and_actual_output_dimensions() {
        let source = json!({"model":"public-name","prompt":"  paint  ","images":[{"image_url":"https://example.invalid/input"}],
            "markup":{"image_url":"data:image/png;base64,fixture","private_field":1},
            "svg":{"model":"author","reasoning":{"effort":"high","unknown":1},"unknown":2},
            "response_format":"url","unknown":"omit"});
        let request =
            ImageRequest::json(Endpoint::Edits, source.as_object().unwrap().clone()).unwrap();
        let body = request.codex_body("gpt-image-2").unwrap();
        assert_eq!(
            body,
            json!({"model":"gpt-image-2","prompt":"  paint  ","images":source["images"],
            "markup":{"image_url":"data:image/png;base64,fixture"},
            "svg":{"model":"author","reasoning":{"effort":"high"}}})
        );
        let mut webp = [0u8; 30];
        webp[..4].copy_from_slice(b"RIFF");
        webp[8..16].copy_from_slice(b"WEBPVP8X");
        webp[24..27].copy_from_slice(&[255, 5, 0]); // 1536
        webp[27..30].copy_from_slice(&[255, 3, 0]); // 1024
        let encoded = STANDARD.encode(webp);
        let mut response = json!({"output_format":"webp","size":"auto","data":[{"b64_json":encoded,"size":"auto"},{"url":"ignored"}]});
        let out = normalize(&mut response, &request, "png").ok().unwrap();
        assert_eq!((out.count, out.tier), (1, Tier::Two));
        assert_eq!(response["size"], "1536x1024");
        assert_eq!(response["data"][0]["model"], "public-name");
        assert_eq!(
            response["data"][0]["url"],
            format!("data:image/webp;base64,{encoded}")
        );
        assert!(response["data"][0].get("b64_json").is_none());
        for mut malformed in [json!({"data":[]}), json!(null), json!([]), json!("error")] {
            assert!(normalize(&mut malformed, &request, "").is_err());
        }
    }
}
