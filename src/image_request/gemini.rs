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
