pub(super) use crate::accounts::oauth_response::bounded_json;
use reqwest::RequestBuilder;
use serde::{Deserialize, de::DeserializeOwned};
#[derive(Deserialize)]
pub(super) struct Tokens {
    pub(super) access_token: String,
    #[serde(default)]
    pub(super) refresh_token: String,
    expires_in: i64,
    #[serde(default)]
    pub(super) token_type: String,
    #[serde(default)]
    pub(super) scope: String,
}

impl Tokens {
    pub(super) fn expires_at(&self) -> i64 {
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
            .timestamp()
            .saturating_add(self.expires_in.saturating_sub(300).max(30))
    }
}

pub(super) async fn read_json<T: DeserializeOwned>(
    request: RequestBuilder,
) -> std::result::Result<T, Option<u16>> {
    let response = request.send().await.map_err(|_| None)?;
    if !response.status().is_success() {
        return Err(Some(response.status().as_u16()));
    }
    bounded_json(response).await
}
