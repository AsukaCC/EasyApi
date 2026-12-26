use crate::gemini_config::UpstreamPolicy;

pub(crate) fn endpoint(raw: &str, policy: &UpstreamPolicy) -> Option<reqwest::Url> {
    let base = raw.trim().trim_end_matches('/');
    let base = if base
        .as_bytes()
        .last_chunk::<3>()
        .is_some_and(|s| s.eq_ignore_ascii_case(b"/v1"))
    {
        base[..base.len() - 3].trim_end_matches('/')
    } else {
        base
    };
    let mut url = policy.validated_base(if raw.trim().is_empty() {
        "https://api.typesafe.ai"
    } else {
        base
    })?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(["v1", "systemone"]);
    Some(url)
}
