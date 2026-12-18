use crate::accounts::{connection_test::bedrock, dto::Object};
use axum::http::{HeaderMap, HeaderValue, header};
use std::sync::Mutex;

pub(super) struct Account {
    credentials: Object,
    pub(super) scheduling_model: String,
    signatures: Mutex<Vec<String>>,
}

const FIELDS: &[&str] = &[
    "auth_mode",
    "api_key",
    "aws_access_key_id",
    "aws_secret_access_key",
    "aws_session_token",
    "aws_region",
];
impl Account {
    pub(super) fn new(credentials: &Object, scheduling_model: &str) -> Self {
        Self {
            credentials: credentials
                .iter()
                .filter(|(k, _)| FIELDS.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            scheduling_model: scheduling_model.into(),
            signatures: Mutex::default(),
        }
    }

    pub(super) fn sign(&self, url: &reqwest::Url, body: &[u8]) -> Result<HeaderMap, &'static str> {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        bedrock::authorize(
            &self.credentials,
            url,
            std::str::from_utf8(body).map_err(|_| "Invalid Messages JSON")?,
            std::time::SystemTime::now(),
            &mut headers,
        )?;
        if let Some(signature) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.starts_with("AWS4-HMAC-SHA256 "))
            .and_then(|v| v.rsplit_once("Signature="))
            .map(|(_, s)| s)
        {
            let mut signatures = self.signatures.lock().unwrap_or_else(|e| e.into_inner());
            if !signatures.iter().any(|s| s == signature) {
                signatures.push(signature.to_owned());
            }
        }
        Ok(headers)
    }

    pub(super) fn echoes_secret(&self, text: &str) -> bool {
        bedrock::echoes_credentials(&self.credentials, text)
            || self
                .credentials
                .get("api_key")
                .and_then(|v| v.as_str())
                .is_some_and(|k| !k.is_empty() && text.contains(k))
            || self
                .signatures
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|s| text.contains(s))
    }

    pub(super) fn secret_window(&self) -> usize {
        [
            "api_key",
            "aws_access_key_id",
            "aws_secret_access_key",
            "aws_session_token",
        ]
        .iter()
        .filter_map(|k| self.credentials.get(*k)?.as_str())
        .map(str::len)
        .max()
        .unwrap_or(0)
        .max(64)
    }
}

impl super::Route {
    /// Derive the control-plane host from the validated, account-selected AWS runtime.
    pub(crate) fn profile_request(
        &self,
        client: &reqwest::Client,
    ) -> Option<reqwest::RequestBuilder> {
        let super::Authorization::Bedrock(account) = &self.authorization else {
            return None;
        };
        let mut url = self.destination.url.clone();
        let host = url.host_str()?.strip_prefix("bedrock-runtime.")?;
        url.set_host(Some(&format!("bedrock.{host}"))).ok()?;
        let segment = url
            .path()
            .strip_prefix("/model/")?
            .strip_suffix("/invoke")?;
        url.set_path(&format!("/inference-profiles/{segment}"));
        let mut headers = HeaderMap::new();
        bedrock::authorize_request(
            &account.credentials,
            &url,
            None,
            std::time::SystemTime::now(),
            &mut headers,
        )
        .ok()?;
        Some(client.get(url).headers(headers))
    }
}
