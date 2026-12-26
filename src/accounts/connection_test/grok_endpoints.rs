use crate::gemini_config::UpstreamPolicy;
use reqwest::Url;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Surface {
    Text,
    Media,
    Voice,
}

pub(super) fn endpoint_path(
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
    match path {
        "/images/edits"
        | "/images/generations"
        | "/videos/generations"
        | "/videos/edits"
        | "/videos/extensions" => {
            endpoint_path(Surface::Media, &path[1..], base, "", oauth, policy)
        }
        _ => None,
    }
}

pub(in crate::accounts) fn api_key_endpoint(base: &str, policy: &UpstreamPolicy) -> Option<Url> {
    endpoint_path(
        Surface::Text,
        "responses",
        base,
        "https://api.x.ai",
        false,
        policy,
    )
}

pub(in crate::accounts) fn responses_endpoint(
    base: &str,
    default: &str,
    policy: &UpstreamPolicy,
) -> Option<Url> {
    endpoint_path(Surface::Text, "responses", base, default, true, policy)
}
