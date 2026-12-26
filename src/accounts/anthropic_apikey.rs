use super::dto::Object;

pub(super) const PASSTHROUGH: &str = "anthropic_passthrough";
pub(super) const AUTH_SCHEME: &str = "anthropic_apikey_auth_scheme";
pub(super) const WEB_SEARCH: &str = "web_search_emulation";

fn fields(platform: &str) -> &'static [&'static str] {
    if platform == "anthropic" {
        &[PASSTHROUGH, AUTH_SCHEME, WEB_SEARCH]
    } else if super::cn_protocol::is_cn_provider(platform) {
        &[AUTH_SCHEME]
    } else {
        &[]
    }
}

pub(super) fn edit(platform: &str, saved: &mut Object, incoming: &mut Object) {
    for &key in fields(platform) {
        if let Some(value) = incoming.remove(key) {
            saved.insert(key.into(), value);
        } else {
            saved.remove(key);
        }
    }
}

#[cfg(test)]
fn normalized_base(base: &reqwest::Url) -> reqwest::Url {
    let mut url = base.clone();
    url.set_path(super::http_destination::escaped_path(base).trim_end_matches('/'));
    url
}

#[cfg(test)]
pub(super) fn count_tokens_url(base: &reqwest::Url) -> Result<reqwest::Url, &'static str> {
    let base = normalized_base(base);
    let raw = base.as_str().trim_end_matches('/');
    reqwest::Url::parse(&format!("{raw}/v1/messages/count_tokens?beta=true"))
        .map_err(|_| "Invalid Anthropic API URL")
}

#[cfg(test)]
pub(super) fn messages_url(base: &reqwest::Url) -> Result<reqwest::Url, &'static str> {
    messages_endpoint(base, false)
}

#[cfg(test)]
pub(super) fn messages_endpoint(
    base: &reqwest::Url,
    relay: bool,
) -> Result<reqwest::Url, &'static str> {
    let base = normalized_base(base);
    let raw = base.as_str().trim_end_matches('/');
    let mut endpoint = format!("{raw}/v1/messages");
    let cloudflare = base.scheme() == "https"
        && base.host_str() == Some("api.cloudflare.com")
        && base.port().is_none()
        && base.query().is_none()
        && base.fragment().is_none()
        && base
            .path()
            .trim_end_matches('/')
            .strip_prefix("/client/v4/accounts/")
            .and_then(|rest| rest.strip_suffix("/ai"))
            .is_some_and(|account| !account.is_empty() && !account.contains('/'));
    if relay || !cloudflare {
        endpoint.push_str("?beta=true");
    }
    reqwest::Url::parse(&endpoint).map_err(|_| "Invalid Anthropic API URL")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn messages_and_count_use_the_pinned_provider_paths() {
        for (base, messages, count) in [
            (
                "https://api.cloudflare.com:443/client/v4/accounts/example/ai/",
                "/client/v4/accounts/example/ai/v1/messages",
                "/client/v4/accounts/example/ai/v1/messages/count_tokens?beta=true",
            ),
            (
                "https://gateway.ai.cloudflare.com/team%2Fone/",
                "/team/one/v1/messages?beta=true",
                "/team/one/v1/messages/count_tokens?beta=true",
            ),
            (
                "https://api.anthropic.com/v1",
                "/v1/v1/messages?beta=true",
                "/v1/v1/messages/count_tokens?beta=true",
            ),
            (
                "https://api.anthropic.com/path/?tenant=one",
                "/path?tenant=one/v1/messages?beta=true",
                "/path?tenant=one/v1/messages/count_tokens?beta=true",
            ),
        ] {
            let base = reqwest::Url::parse(base).unwrap();
            assert_eq!(
                messages_url(&base)
                    .unwrap()
                    .as_str()
                    .strip_prefix(&base.origin().ascii_serialization())
                    .unwrap(),
                messages
            );
            assert_eq!(
                count_tokens_url(&base)
                    .unwrap()
                    .as_str()
                    .strip_prefix(&base.origin().ascii_serialization())
                    .unwrap(),
                count
            );
        }
    }
}
