use super::Transport;
use crate::accounts::http_destination::Destination;
use crate::accounts::models;
use reqwest::Url;

const OFFICIAL: &str = "https://api.openai.com";

impl Destination {
    pub(super) fn systemone(
        transport: &Transport<'_>,
        raw: &str,
        policy: &crate::gemini_config::UpstreamPolicy,
    ) -> Option<Self> {
        let Transport::Http(origin, _) = transport else {
            return None;
        };
        let url = crate::accounts::connection_test::typesafe_endpoint(raw, policy)?;
        if origin.is_some_and(|o| o != url.origin().ascii_serialization()) {
            return None;
        }
        Some(Self::new(&url, url.clone(), !policy.allow_private_hosts))
    }
    pub(super) fn codex(transport: &Transport<'_>) -> Option<Self> {
        let origin = match transport {
            Transport::Http(origin, _) | Transport::WebSocket { origin, .. } => origin,
        };
        let url = Url::parse("https://chatgpt.com/backend-api/codex/responses")
            .expect("fixed OAuth endpoint");
        if origin.is_some_and(|v| v != url.origin().ascii_serialization()) {
            return None;
        }
        Some(Self::new(&url, url.clone(), false))
    }
    pub(super) fn codex_image(
        transport: &Transport<'_>,
        endpoint: crate::image_request::Endpoint,
    ) -> Option<Self> {
        if !matches!(transport, Transport::Http(..)) {
            return None;
        }
        let mut destination = Self::codex(transport)?;
        destination.url.set_path(endpoint.codex_path());
        Some(destination)
    }
    pub(super) fn grok(
        transport: &Transport<'_>,
        raw: &str,
        oauth_default: Option<&str>,
        policy: &crate::gemini_config::UpstreamPolicy,
        path: &str,
    ) -> Option<Self> {
        let origin = match transport {
            Transport::Http(origin, _) => origin,
            Transport::WebSocket {
                origin,
                allow_http_bridge: true,
                ..
            } if path == "/responses" => origin,
            _ => return None,
        };
        let raw = raw.trim();
        // An explicit invalid override must never fall back to a different credential recipient.
        let url = match path {
            "/custom-voices"
            | "/images/generations"
            | "/images/edits"
            | "/videos/generations"
            | "/videos/edits"
            | "/videos/extensions" => crate::accounts::connection_test::grok_media_endpoint(
                raw,
                oauth_default.is_some(),
                path,
                policy,
            )?,
            "/chat/completions" if oauth_default.is_none() => {
                let mut url = crate::accounts::connection_test::grok_api_key_endpoint(raw, policy)?;
                url.path_segments_mut()
                    .ok()?
                    .pop()
                    .extend(["chat", "completions"]);
                url
            }
            "/responses" => match oauth_default {
                Some(default) => crate::accounts::connection_test::grok_responses_endpoint(
                    if raw.is_empty() { default } else { raw },
                    "",
                    policy,
                )?,
                None => crate::accounts::connection_test::grok_api_key_endpoint(raw, policy)?,
            },
            _ => return None,
        };
        if origin.is_some_and(|o| o != url.origin().ascii_serialization()) {
            return None;
        }
        Some(Self::new(&url, url.clone(), !policy.allow_private_hosts))
    }
    pub(super) fn grok_video_status(
        transport: &Transport<'_>,
        raw: &str,
        oauth_default: Option<&str>,
        policy: &crate::gemini_config::UpstreamPolicy,
        id: &str,
    ) -> Option<Self> {
        if id.is_empty() || matches!(id, "." | "..") || id.chars().any(char::is_control) {
            return None;
        }
        let mut dest = Self::grok(transport, raw, oauth_default, policy, "/videos/generations")?;
        dest.url.path_segments_mut().ok()?.pop().push(id);
        Some(dest)
    }

    pub(super) fn select(
        transport: &Transport<'_>,
        platform: &str,
        raw: &str,
        policy: &crate::gemini_config::UpstreamPolicy,
        path: &str,
    ) -> Option<Self> {
        let raw = raw.trim();
        if platform == "grok" {
            return Self::grok(transport, raw, None, policy, path);
        }
        let official = match platform {
            "openai" => OFFICIAL,
            "deepseek" => "https://api.deepseek.com",
            "opencode_go" | "kimi" | "zhipu" | "minimax" if !raw.is_empty() => raw,
            _ => return None,
        };
        let configured = if raw.is_empty() { official } else { raw };
        let (_, authority_path) = configured.split_once("://")?;
        if authority_path.starts_with(['/', '?', '#']) || configured.contains('\\') {
            return None;
        }
        let origin = match transport {
            Transport::Http(origin, _) | Transport::WebSocket { origin, .. } => *origin,
        };
        let (url, check_address) = match origin {
            Some(origin) => {
                let url = Url::parse(configured).ok()?;
                if !matches!(url.scheme(), "http" | "https")
                    || url.origin().ascii_serialization() != origin
                    || !url.username().is_empty()
                    || url.password().is_some()
                {
                    return None;
                }
                (url, false)
            }
            None if raw.is_empty() => (Url::parse(official).ok()?, false),
            None => (
                policy.validated_base(configured)?,
                !policy.allow_private_hosts,
            ),
        };
        let endpoint = if (crate::accounts::cn_protocol::is_cn_provider(platform)
            && path == "/messages")
            || (platform == "deepseek" && path == "/responses")
        {
            let mut endpoint = url.clone();
            let canonical = crate::accounts::http_destination::escaped_path(&url);
            let base = canonical.trim_end_matches('/');
            if path == "/messages" {
                endpoint.set_path(&format!("{base}/v1/messages"));
            } else {
                endpoint.set_path(&format!(
                    "{}{path}",
                    base.strip_suffix(path).unwrap_or(base)
                ));
            }
            endpoint.set_fragment(None);
            endpoint
        } else {
            models::openai_endpoint(url.clone(), path)
        };
        Some(Self::new(&url, endpoint, check_address))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn grok_oauth_validates_the_effective_destination_before_sending() {
        let origin = "https://eu-west-1.api.x.ai";
        let http = Transport::Http(Some(origin), &[]);
        let bridge = Transport::WebSocket {
            require_passthrough: false,
            origin: Some(origin),
            allow_http_bridge: true,
            continuation: None,
            held_slot: None,
            excluded: &[],
        };
        for transport in [http, bridge] {
            let select = |raw: &str| {
                Destination::grok(
                    &transport,
                    raw,
                    Some(origin),
                    &Default::default(),
                    "/responses",
                )
            };
            assert_eq!(
                select("").unwrap().url.as_str(),
                format!("{origin}/v1/responses")
            );
            for raw in [
                "bad",
                "https://api.x.ai",
                "https://name@eu-west-1.api.x.ai",
                "https://eu-west-1.api.x.ai/v1?key=fixture",
            ] {
                assert!(select(raw).is_none());
            }
        }
    }

    #[test]
    fn grok_media_uses_the_selected_origin_and_fixed_image_paths() {
        let http = Transport::Http(Some("https://api.x.ai"), &[]);
        let dest = |base: &str| {
            Destination::grok(
                &http,
                base,
                Some("https://cli-chat-proxy.grok.com/v1"),
                &Default::default(),
                "/images/edits",
            )
        };
        assert_eq!(
            dest("").unwrap().url.as_str(),
            "https://api.x.ai/v1/images/edits"
        );
        assert_eq!(
            dest("https://cli-chat-proxy.grok.com/v1")
                .unwrap()
                .url
                .as_str(),
            "https://api.x.ai/v1/images/edits"
        );
        for base in [
            "invalid",
            "https://example.invalid/v1",
            "https://api.x.ai/v1?key=fixture",
        ] {
            assert!(dest(base).is_none());
        }
    }

    #[test]
    fn oauth_responses_only_targets_the_official_http_origin() {
        let official = "https://chatgpt.com";
        let socket = |origin, allow_http_bridge| {
            Destination::codex(&Transport::WebSocket {
                require_passthrough: false,
                allow_http_bridge,
                origin,
                excluded: &[],
                held_slot: None,
                continuation: None,
            })
        };
        for origin in [None, Some(official)] {
            let endpoint = Destination::codex(&Transport::Http(origin, &[])).unwrap();
            for bridge in [false, true] {
                assert_eq!(socket(origin, bridge).unwrap().url, endpoint.url);
            }
            assert_eq!(
                endpoint.url.as_str(),
                "https://chatgpt.com/backend-api/codex/responses"
            );
        }
        for origin in [
            "http://chatgpt.com",
            "https://chatgpt.com.invalid",
            "https://chatgpt.com:8443",
        ] {
            assert!(Destination::codex(&Transport::Http(Some(origin), &[])).is_none());
            for bridge in [false, true] {
                assert!(socket(Some(origin), bridge).is_none());
            }
        }
    }

    #[test]
    fn pinned_http_path_uses_the_saved_version_and_query() {
        let select = |transport: &Transport<'_>, base: Option<&Value>| {
            Destination::select(
                transport,
                "openai",
                base.and_then(Value::as_str).unwrap_or_default(),
                &Default::default(),
                "/responses",
            )
        };
        let origin = "https://fixture.example";
        let http = Transport::Http(Some(origin), &[]);
        for (base, expected) in [
            ("/", "/v1/responses"),
            ("/prefix", "/prefix/v1/responses"),
            ("/v1/", "/v1/responses"),
            ("/team%2Fv2%2F", "/team/v2/responses"),
            ("/a%25b/v1", "/a%25b/v1/responses"),
            ("/api/V3.1", "/api/V3.1/responses"),
            ("/v2beta1", "/v2beta1/responses"),
            ("/v4foo", "/v4foo/v1/responses"),
            ("/x/responses/?q=1&q=2#unused", "/x/responses?q=1&q=2"),
            ("/v1?next=/", "/v1/responses?next=/"),
        ] {
            let dst = select(&http, Some(&json!(format!("{origin}{base}")))).unwrap();
            assert_eq!(dst.url.as_str(), format!("{origin}{expected}"));
        }
        let dst = select(
            &http,
            Some(&json!(format!(
                "{origin}/v1?tenant=a&&%6bey=fixture%2Fvalue"
            ))),
        )
        .unwrap();
        assert!(dst.echoes_secret("fixture/value") && dst.echoes_secret("fixture%2Fvalue"));
        assert!(!dst.echoes_secret("tenant=a"));
        for raw in [
            "https://fixture.example.invalid/v1",
            "https://user@fixture.example/v1",
            "https://fixture.example:8888/v1",
        ] {
            assert!(select(&http, Some(&json!(raw))).is_none());
        }
        let ws = Transport::WebSocket {
            require_passthrough: false,
            allow_http_bridge: false,
            origin: Some(origin),
            excluded: &[],
            held_slot: None,
            continuation: None,
        };
        let dst = select(&ws, Some(&json!(format!("{origin}/x/v3?tenant=a")))).unwrap();
        assert_eq!(
            dst.url.as_str(),
            format!("{origin}/x/v3/responses?tenant=a")
        );
        assert!(select(&ws, Some(&json!("https://other.example/v1"))).is_none());
        assert!(
            select(
                &Transport::WebSocket {
                    require_passthrough: false,
                    allow_http_bridge: false,
                    origin: None,
                    excluded: &[],
                    held_slot: None,
                    continuation: None
                },
                Some(&json!("http://localhost/v1"))
            )
            .is_none()
        );
    }
}
