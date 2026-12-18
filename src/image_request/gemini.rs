use serde_json::Value;

pub(crate) fn image_model(model: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    let name = lower.strip_prefix("models/").unwrap_or(&lower);
    [
        "gemini-2.5-flash-image",
        "gemini-3-pro-image",
        "gemini-3.1-flash-image",
        "gemini-3.1-flash-lite-image",
    ]
    .iter()
    .any(|base| {
        name.strip_prefix(base)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with('-'))
    })
}

pub(crate) fn image_count(response: &Value) -> u64 {
    response["candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|candidate| {
            candidate["content"]["parts"]
                .as_array()
                .into_iter()
                .flatten()
        })
        .filter(|part| {
            ["inlineData", "inline_data", "fileData", "file_data"]
                .iter()
                .any(|&key| {
                    let media = &part[key];
                    let mime = media
                        .get("mimeType")
                        .or_else(|| media.get("mime_type"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let data = if key.starts_with("file") {
                        media.get("fileUri").or_else(|| media.get("file_uri"))
                    } else {
                        media.get("data")
                    };
                    ["image/gif", "image/jpeg", "image/png", "image/webp"]
                        .iter()
                        .any(|allowed| mime.eq_ignore_ascii_case(allowed))
                        && data
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.trim().is_empty())
                })
        })
        .count() as u64
}
