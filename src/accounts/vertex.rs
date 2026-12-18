use super::gemini_request::Action;
use super::{crypto, dto::PrivateFields, oauth_response};
use crate::{Store, proxies::ForwardProxy};
use axum::http::HeaderValue;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::Url;
use rsa::{
    RsaPrivateKey,
    pkcs1::{DecodeRsaPrivateKey, EncodeRsaPrivateKey},
    pkcs8::DecodePrivateKey,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const KEY_ERROR: &str = "Invalid Vertex service account credentials";
const TOKEN_ERROR: &str = "Failed to obtain Vertex access token";
pub(super) const PATH_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~')
    .remove(b'$')
    .remove(b'&')
    .remove(b'+')
    .remove(b':')
    .remove(b'=')
    .remove(b'@');
fn credential<'a>(fields: &'a PrivateFields, name: &str) -> &'a str {
    fields
        .credentials
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Publisher<'a> {
    Google {
        action: Action,
        cached_location: Option<&'a str>,
    },
    Anthropic,
}

fn multi_region_model(model: &str) -> bool {
    let model_name = model.rsplit('/').next().unwrap_or(model).trim();
    matches!(
        model_name,
        "gemini-3.1-flash-image"
            | "gemini-3.1-flash-lite"
            | "gemini-3.5-flash"
            | "gemini-3.5-flash-lite"
            | "gemini-3.6-flash"
            | "gemini-3.7-flash"
            | "gemini-3.8-flash"
            | "gemini-4-argon"
    )
}

fn request_location<'a>(
    publisher: Publisher<'a>,
    fields: &'a PrivateFields,
    model: &str,
) -> &'a str {
    let override_location = fields
        .credentials
        .get("vertex_model_locations")
        .and_then(|map| map.get(model))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let cached_location = match publisher {
        Publisher::Google {
            cached_location, ..
        } => cached_location,
        Publisher::Anthropic => None,
    };
    cached_location.or(override_location).unwrap_or_else(|| {
        let location = ["location", "vertex_location"]
            .into_iter()
            .map(|key| credential(fields, key))
            .find(|s| !s.is_empty())
            .unwrap_or("us-central1");
        if matches!(publisher, Publisher::Google { .. })
            && matches!(location, "us" | "eu")
            && !multi_region_model(model)
        {
            "global"
        } else {
            location
        }
    })
}

pub(super) fn regional_google_price(
    fields: &PrivateFields,
    model: &str,
    cached_location: Option<&str>,
) -> bool {
    if !multi_region_model(model) {
        return false;
    }
    if credential(fields, "auth_mode") == "apikey"
        && credential(fields, "project_id").is_empty()
        && ServiceKey::read(fields).is_err()
    {
        return false;
    }
    let location = request_location(
        Publisher::Google {
            action: Action::Generate,
            cached_location,
        },
        fields,
        model.trim(),
    );
    matches!(location, "us" | "eu")
}
fn endpoint(
    publisher: Publisher<'_>,
    fields: &PrivateFields,
    project: &str,
    model: &str,
) -> Result<Url, &'static str> {
    let model = model.trim();
    if model.is_empty() || matches!(project, "." | "..") {
        return Err("Invalid Vertex model or project");
    }
    if publisher == Publisher::Anthropic && project.is_empty() {
        return Err("Vertex project is required");
    }
    let mut host = "aiplatform.googleapis.com".to_owned();
    let mut path = "/v1".to_owned();
    if !project.is_empty() {
        let location = request_location(publisher, fields, model);
        if !location
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err("Invalid Vertex location");
        }
        host = match location {
            "global" => host,
            "us" | "eu" => format!("aiplatform.{location}.rep.googleapis.com"),
            _ => format!("{location}-aiplatform.googleapis.com"),
        };
        path = format!(
            "/v1/projects/{}/locations/{location}",
            utf8_percent_encode(project, PATH_SEGMENT)
        );
    }
    let (name, method, query) = match publisher {
        Publisher::Google { action, .. } => ("google", action.method(), action.query()),
        Publisher::Anthropic => ("anthropic", "streamRawPredict", None),
    };
    let mut url = Url::parse(&format!(
        "https://{host}{path}/publishers/{name}/models/{}:{method}",
        utf8_percent_encode(model, PATH_SEGMENT)
    ))
    .map_err(|_| "Invalid Vertex endpoint")?;
    url.set_query(query);
    Ok(url)
}

#[derive(Deserialize)]
struct ServiceKey {
    private_key: String,
    client_email: String,
    project_id: String,
    private_key_id: Option<String>,
}
impl ServiceKey {
    fn read(fields: &PrivateFields) -> Result<Self, &'static str> {
        let names = ["service_account_json", "service_account"];
        let key: Self = if let Some(raw) = names
            .iter()
            .map(|name| credential(fields, name))
            .find(|s| !s.is_empty())
        {
            serde_json::from_str(raw)
        } else {
            let object = names
                .iter()
                .filter_map(|name| fields.credentials.get(*name))
                .find(|v| v.is_object())
                .ok_or(KEY_ERROR)?;
            Self::deserialize(object)
        }
        .map_err(|_| KEY_ERROR)?;
        if [&key.private_key, &key.project_id, &key.client_email]
            .iter()
            .any(|s| s.trim().is_empty())
        {
            return Err(KEY_ERROR);
        }
        Ok(key)
    }
    fn assertion(&self) -> Result<String, &'static str> {
        let private = RsaPrivateKey::from_pkcs8_pem(&self.private_key)
            .or_else(|_| RsaPrivateKey::from_pkcs1_pem(&self.private_key))
            .map_err(|_| KEY_ERROR)?;
        let der = private.to_pkcs1_der().map_err(|_| KEY_ERROR)?;
        let mut header = Header::new(Algorithm::RS256);
        header.kid = self.private_key_id.clone().filter(|s| !s.trim().is_empty());
        let now = jsonwebtoken::get_current_timestamp();
        let claims = json!({"iss":self.client_email,"scope":"https://www.googleapis.com/auth/cloud-platform","aud":TOKEN_URL,"iat":now,"exp":now+3600});
        jsonwebtoken::encode(&header, &claims, &EncodingKey::from_rsa_der(der.as_bytes()))
            .map_err(|_| KEY_ERROR)
    }
}

struct CachedToken {
    identity: [u8; 32],
    until: Instant,
    bearer: HeaderValue,
}
#[derive(Default)]
pub(crate) struct TokenCache {
    slots: [Mutex<Option<CachedToken>>; 32],
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: i64,
}
async fn token(
    store: &Store,
    id: &str,
    credential_tag: &[u8],
    key: &ServiceKey,
    proxy: Option<&ForwardProxy>,
) -> Result<HeaderValue, &'static str> {
    let mut hash = Sha256::new();
    hash.update(id.as_bytes());
    hash.update(credential_tag);
    if let Some(proxy) = proxy {
        hash.update(&proxy.tag);
    }
    let identity: [u8; 32] = hash.finalize().into();
    // Each slot serializes token exchanges and owns at most one cached credential.
    let mut slot = store.9.slots[usize::from(identity[0]) % store.9.slots.len()]
        .lock()
        .await;
    if let Some(cached) = slot
        .as_ref()
        .filter(|v| v.identity == identity && v.until > Instant::now())
    {
        return Ok(cached.bearer.clone());
    }
    let mut client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15));
    if let Some(proxy) = proxy {
        client = client.proxy(proxy.route.clone());
    }
    let assertion = Zeroizing::new(key.assertion()?);
    let form = form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer")
        .append_pair("assertion", &assertion)
        .finish();
    let response = client
        .build()
        .map_err(|_| TOKEN_ERROR)?
        .post(TOKEN_URL)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .await
        .map_err(|_| TOKEN_ERROR)?;
    if !response.status().is_success() {
        return Err(TOKEN_ERROR);
    }
    let response: TokenResponse = oauth_response::bounded_json(response)
        .await
        .map_err(|_| TOKEN_ERROR)?;
    let access = response.access_token.trim();
    if access.is_empty() {
        return Err(TOKEN_ERROR);
    }
    let mut bearer = HeaderValue::from_str(&format!("Bearer {access}")).map_err(|_| TOKEN_ERROR)?;
    bearer.set_sensitive(true);
    let ttl = match response.expires_in {
        ..=0 => 3300,
        t if t > 300 => t - 300,
        t => t,
    };
    if let Some(until) = Instant::now().checked_add(Duration::from_secs(ttl as u64)) {
        *slot = Some(CachedToken {
            identity,
            until,
            bearer: bearer.clone(),
        });
    }
    Ok(bearer)
}

pub(super) struct ServiceTarget {
    pub url: Url,
    key: ServiceKey,
    platform: &'static str,
}

impl ServiceTarget {
    pub fn new(
        publisher: Publisher<'_>,
        fields: &PrivateFields,
        model: &str,
    ) -> Result<Self, &'static str> {
        let key = ServiceKey::read(fields)?;
        let project = credential(fields, "project_id");
        let project = if project.is_empty() {
            key.project_id.trim()
        } else {
            project
        };
        let url = endpoint(publisher, fields, project, model)?;
        Ok(Self {
            url,
            key,
            platform: match publisher {
                Publisher::Google { .. } => "gemini",
                Publisher::Anthropic => "anthropic",
            },
        })
    }
    pub async fn bearer(
        &self,
        store: &Store,
        id: &str,
        credentials: &super::dto::Object,
        proxy: Option<&ForwardProxy>,
    ) -> Result<HeaderValue, &'static str> {
        let tag = crypto::credential_tag(&store.1, self.platform, "service_account", credentials)
            .map_err(|_| KEY_ERROR)?;
        self.bearer_for_tag(store, id, &tag, proxy).await
    }

    pub(super) async fn bearer_for_tag(
        &self,
        store: &Store,
        id: &str,
        tag: &[u8],
        proxy: Option<&ForwardProxy>,
    ) -> Result<HeaderValue, &'static str> {
        token(store, id, tag, &self.key, proxy).await
    }

    pub(super) fn longest_key_line(&self) -> usize {
        self.key
            .private_key
            .lines()
            .map(str::len)
            .max()
            .unwrap_or(0)
    }
    pub fn echoes_key(&self, text: &str) -> bool {
        text.contains(self.key.private_key.trim())
            || self
                .key
                .private_key
                .lines()
                .map(str::trim)
                .filter(|s| s.len() >= 16 && !s.starts_with("-----"))
                .any(|s| text.contains(s))
    }
}

pub(super) async fn target(
    publisher: Publisher<'_>,
    store: &Store,
    id: &str,
    fields: &PrivateFields,
    model: &str,
    proxy: Option<&ForwardProxy>,
) -> Result<(Url, &'static str, HeaderValue), &'static str> {
    let project = credential(fields, "project_id");
    if matches!(publisher, Publisher::Google { .. }) && credential(fields, "auth_mode") == "apikey"
    {
        let api = credential(fields, "api_key");
        if api.is_empty() {
            return Err("Vertex API key not configured");
        }
        let mut header = HeaderValue::from_str(api).map_err(|_| KEY_ERROR)?;
        header.set_sensitive(true);
        let fallback = if project.is_empty() {
            ServiceKey::read(fields).ok()
        } else {
            None
        };
        let project = fallback
            .as_ref()
            .map(|key| key.project_id.trim())
            .unwrap_or(project);
        return Ok((
            endpoint(publisher, fields, project, model)?,
            "x-goog-api-key",
            header,
        ));
    }
    let target = ServiceTarget::new(publisher, fields, model)?;
    let bearer = target.bearer(store, id, &fields.credentials, proxy).await?;
    Ok((target.url, "authorization", bearer))
}
