use crate::accounts::grok_quota::grok_canonical;

pub(super) fn grok_image(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    let id = ["xai/", "x-ai/", "grok/"]
        .into_iter()
        .find_map(|prefix| lower.strip_prefix(prefix))
        .unwrap_or(&lower)
        .trim();
    matches!(
        grok_canonical(id),
        "grok-4.3"
            | "grok-4.5"
            | "grok-4.6"
            | "grok-build-0.1"
            | "grok-4.20-0309-reasoning"
            | "grok-4.20-0309-non-reasoning"
            | "grok-4.20-multi-agent-0309"
    )
}
