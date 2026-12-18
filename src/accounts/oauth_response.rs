use serde::de::DeserializeOwned;

pub(crate) async fn bounded_json<T: DeserializeOwned>(
    response: reqwest::Response,
) -> Result<T, Option<u16>> {
    bounded_json_with_limit(response, 1024 * 1024).await
}

pub(crate) async fn bounded_json_with_limit<T: DeserializeOwned>(
    response: reqwest::Response,
    limit: usize,
) -> Result<T, Option<u16>> {
    read_json(response, limit).await.map_err(|err| match err {
        ReadError::Transport => None,
        ReadError::TooLarge | ReadError::InvalidJson => Some(200),
    })
}

pub(super) enum ReadError {
    Transport,
    TooLarge,
    InvalidJson,
}

impl ReadError {
    pub(super) fn message(&self) -> &'static str {
        match self {
            Self::Transport => "Failed to read response",
            Self::TooLarge => "Upstream response too large",
            Self::InvalidJson => "Failed to parse response",
        }
    }
}

pub(super) async fn read_json<T: DeserializeOwned>(
    response: reqwest::Response,
    limit: usize,
) -> Result<T, ReadError> {
    serde_json::from_slice(&read_bytes(response, limit).await?).map_err(|_| ReadError::InvalidJson)
}

pub(super) async fn read_bytes(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, ReadError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ReadError::Transport)? {
        if chunk.len() > limit - bytes.len() {
            return Err(ReadError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub(super) fn client(proxy: Option<&str>) -> super::Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none());
    if let Some(url) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(url).map_err(|_| super::Error::Storage)?);
    }
    builder.build().map_err(|_| super::Error::Storage)
}
