//! Google service-account authorization for Anthropic Messages and token counting.
use super::super::{dto::PrivateFields, vertex};
use axum::http::{HeaderMap, HeaderValue, header};
use std::sync::OnceLock;

pub(super) struct VertexMessages {
    target: vertex::ServiceTarget,
    bearer: OnceLock<HeaderValue>,
}

impl VertexMessages {
    pub(super) fn new(fields: &PrivateFields, model: &str) -> Option<Self> {
        let target =
            vertex::ServiceTarget::new(vertex::Publisher::Anthropic, fields, model).ok()?;
        Some(Self {
            target,
            bearer: OnceLock::new(),
        })
    }

    pub(super) fn url(&self, stream: bool) -> reqwest::Url {
        let mut url = self.target.url.clone();
        if !stream {
            let path = url
                .path()
                .strip_suffix(":streamRawPredict")
                .expect("Anthropic Vertex endpoint");
            url.set_path(&format!("{path}:rawPredict"));
        }
        url
    }

    pub(super) fn count_url(&self) -> reqwest::Url {
        // The mapped model selects the region but belongs in the JSON body for counts.
        let mut url = self.target.url.clone();
        url.path_segments_mut()
            .expect("Google HTTPS endpoint")
            .pop()
            .push("count-tokens:rawPredict");
        url
    }

    pub(super) async fn authorize(
        &self,
        store: &crate::Store,
        route: &super::Route,
        headers: &mut HeaderMap,
    ) -> Result<(), &'static str> {
        let bearer = self
            .target
            .bearer_for_tag(
                store,
                &route.account_id,
                &route.credential_tag,
                route.proxy.as_ref(),
            )
            .await?;
        headers.insert(
            header::AUTHORIZATION,
            self.bearer.get_or_init(|| bearer).clone(),
        );
        Ok(())
    }

    pub(super) fn echoes_secret(&self, text: &str) -> bool {
        self.target.echoes_key(text)
            || self
                .bearer
                .get()
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .is_some_and(|v| text.contains(v))
    }

    pub(super) fn secret_window(&self) -> usize {
        self.bearer
            .get()
            .map_or(0, |v| v.as_bytes().len())
            .max(self.target.longest_key_line())
    }
}

pub(super) fn headers(client: &HeaderMap, beta: Option<HeaderValue>) -> HeaderMap {
    let mut headers = super::passthrough::request_headers(client);
    headers.remove("anthropic-version");
    headers.remove("anthropic-beta");
    let mut kept = Vec::new();
    if let Some(beta) = &beta {
        for token in beta
            .as_bytes()
            .split(|b| *b == b',')
            .map(<[u8]>::trim_ascii)
        {
            if matches!(
                token,
                b"context-1m-2025-08-07"
                    | b"context-management-2025-06-27"
                    | b"fine-grained-tool-streaming-2025-05-14"
                    | b"interleaved-thinking-2025-05-14"
            ) && !kept.contains(&token)
            {
                kept.push(token);
            }
        }
    }
    if !kept.is_empty() {
        headers.insert(
            "anthropic-beta",
            HeaderValue::from_bytes(&kept.join(&b',')).expect("static beta tokens"),
        );
    }
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::ACCEPT_ENCODING,
        HeaderValue::from_static("identity"),
    );
    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_uses_the_mapped_models_location_and_a_fixed_operation() {
        let model = "claude-sonnet-4-5@20250929";
        let fields = serde_json::from_value(serde_json::json!({
            "credentials": {"service_account":{"project_id":"fixture","client_email":"fixture@example.test","private_key":"synthetic"},
                "location":"global","vertex_model_locations":{(model):"europe-west1"}}
        })).unwrap();
        let target = VertexMessages::new(&fields, model).unwrap();
        assert_eq!(
            target.count_url().as_str(),
            "https://europe-west1-aiplatform.googleapis.com/v1/projects/fixture/locations/europe-west1/publishers/anthropic/models/count-tokens:rawPredict"
        );
        assert!(
            target
                .url(false)
                .path()
                .ends_with("/claude-sonnet-4-5@20250929:rawPredict")
        );
    }

    #[test]
    fn replaces_client_credentials_version_and_beta_before_service_authorization() {
        let mut client = HeaderMap::new();
        for name in [
            "authorization",
            "x-api-key",
            "x-goog-api-key",
            "cookie",
            "anthropic-version",
            "anthropic-beta",
            "content-type",
        ] {
            client.insert(name, HeaderValue::from_static("client-value"));
        }
        client.insert("x-client-request-id", HeaderValue::from_static("trace"));
        let beta = HeaderValue::from_static(
            "unknown, interleaved-thinking-2025-05-14, interleaved-thinking-2025-05-14",
        );
        let out = headers(&client, Some(beta));
        for name in [
            "authorization",
            "x-api-key",
            "x-goog-api-key",
            "cookie",
            "anthropic-version",
        ] {
            assert!(!out.contains_key(name));
        }
        assert_eq!(out["x-client-request-id"], "trace");
        assert_eq!(out["anthropic-beta"], "interleaved-thinking-2025-05-14");
        assert_eq!(out["content-type"], "application/json");
        assert!(!headers(&client, None).contains_key("anthropic-beta"));
    }
}
