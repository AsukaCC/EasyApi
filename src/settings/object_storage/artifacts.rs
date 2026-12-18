//! Private request objects never receive a public link. Completed outputs do.
use super::{Image, Kind, repo, s3};
use crate::Store;
use axum::{
    body::Bytes,
    http::{Method, header},
};
use reqwest::{Client, Url};
use std::time::Duration;

pub(crate) struct Artifacts {
    config: Image,
    client: Client,
}

impl Artifacts {
    pub(crate) async fn current(store: &Store) -> Result<Option<Self>, ()> {
        let mut tx = store.0.begin().await.map_err(|_| ())?;
        let mut config = repo::load::<Image>(store, &mut tx, Kind::Image)
            .await
            .map_err(|_| ())?
            .unwrap_or_else(|| store.8.image_storage.clone());
        if !config.enabled {
            return Ok(None);
        }
        if config.reuse_backup_s3 {
            let Some(backup) = repo::load(store, &mut tx, Kind::Backup)
                .await
                .map_err(|_| ())?
            else {
                return Ok(None);
            };
            config.inherit(backup);
        }
        tx.commit().await.map_err(|_| ())?;
        config.normalize();
        let cfg = &config.s3;
        if cfg.bucket.is_empty() || cfg.access_key_id.is_empty() || cfg.secret_access_key.is_empty()
        {
            return Ok(None);
        }
        s3::address(cfg, &cfg.region, None).map_err(|_| ())?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|_| ())?;
        Ok(Some(Self { config, client }))
    }

    fn address(&self, key: &str) -> Result<Url, ()> {
        s3::address(&self.config.s3, &self.config.s3.region, Some(key)).map_err(|_| ())
    }

    async fn request(
        &self,
        key: &str,
        method: Method,
        data: Option<(&str, Bytes)>,
    ) -> Result<reqwest::Response, ()> {
        let cfg = &self.config.s3;
        s3::send(
            &self.client,
            cfg,
            &cfg.region,
            &self.address(key)?,
            method,
            data,
        )
        .await
        .map_err(|_| ())
    }
    pub(crate) async fn put(&self, key: &str, mime: &str, bytes: Bytes) -> Result<(), ()> {
        self.request(key, Method::PUT, Some((mime, bytes)))
            .await
            .map(drop)
    }
    pub(crate) async fn get(&self, key: &str, limit: usize) -> Result<Bytes, ()> {
        let response = self.request(key, Method::GET, None).await?;
        bounded(response, limit).await
    }
    pub(crate) async fn delete(&self, key: &str) -> Result<(), ()> {
        self.request(key, Method::DELETE, None).await.map(drop)
    }

    pub(crate) async fn rewrite(
        &self,
        id: &str,
        mut result: serde_json::Value,
    ) -> Result<serde_json::Value, ()> {
        if let Some(data) = result.as_object_mut().ok_or(())?.get_mut("data")
            && !data.is_null()
        {
            let mut uploaded = Vec::<String>::new();
            for (index, item) in data.as_array_mut().ok_or(())?.iter_mut().enumerate() {
                let (key, url) = match self.store_item(id, index, item).await {
                    Ok(object) => object,
                    Err(()) => {
                        for key in uploaded {
                            let _ = self.delete(&key).await;
                        }
                        return Err(());
                    }
                };
                uploaded.push(key);
                let fields = item.as_object_mut().ok_or(())?;
                fields.remove("b64_json");
                fields.insert("url".into(), url.into());
            }
        }
        Ok(result)
    }

    async fn store_item(
        &self,
        id: &str,
        index: usize,
        item: &serde_json::Value,
    ) -> Result<(String, String), ()> {
        let (bytes, mime) = self.image(item).await?;
        let ext = match mime.as_str() {
            "image/jpeg" | "image/jpg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            _ => "png",
        };
        let key = format!("{}{id}-{index}.{ext}", self.config.s3.prefix);
        let url = if self.config.public_base_url.is_empty() {
            let secs = u64::try_from(self.config.presign_expiry_hours)
                .ok()
                .and_then(|v| v.checked_mul(3600))
                .ok_or(())?;
            s3::presigned(
                &self.config.s3,
                self.address(&key)?,
                Duration::from_secs(secs),
            )
            .map_err(|_| ())?
        } else {
            format!(
                "{}/{}",
                self.config.public_base_url.trim_end_matches('/'),
                key.trim_start_matches('/')
            )
        };
        self.put(&key, &mime, bytes).await?;
        Ok((key, url))
    }

    async fn image(&self, item: &serde_json::Value) -> Result<(Bytes, String), ()> {
        let field = |k: &str| item[k].as_str().map(str::trim).filter(|v| !v.is_empty());
        if let Some(raw) = field("b64_json") {
            let bytes = decode(raw, None)?;
            let mime = sniff(&bytes).unwrap_or("image/png").to_owned();
            return Ok((bytes, mime));
        }
        let raw = field("url").ok_or(())?;
        let limit = usize::try_from(self.config.max_download_bytes).map_err(|_| ())?;
        if raw
            .get(..5)
            .is_some_and(|v| v.eq_ignore_ascii_case("data:"))
        {
            let (head, data) = raw[5..].split_once(',').ok_or(())?;
            let (mime, encoding) = head.rsplit_once(';').ok_or(())?;
            if !encoding.trim().eq_ignore_ascii_case("base64")
                || mime
                    .split(';')
                    .any(|p| p.trim().eq_ignore_ascii_case("base64"))
            {
                return Err(());
            }
            let mime: mime::Mime = mime.trim().parse().map_err(|_| ())?;
            if mime.type_() != mime::IMAGE {
                return Err(());
            }
            let declared = mime.essence_str();
            let bytes = decode(data, Some(limit))?;
            let mime = sniff(&bytes).unwrap_or(declared).to_owned();
            return Ok((bytes, mime));
        }
        tokio::time::timeout(Duration::from_secs(60), download(raw, limit))
            .await
            .map_err(|_| ())?
    }
}

fn decode(raw: &str, limit: Option<usize>) -> Result<Bytes, ()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let raw = raw.replace(['\r', '\n'], "");
    if limit.is_some_and(|n| raw.len() > n.div_ceil(3).saturating_mul(4)) {
        return Err(());
    }
    let bytes = STANDARD.decode(raw).map_err(|_| ())?;
    if limit.is_some_and(|n| bytes.len() > n) {
        return Err(());
    }
    Ok(bytes.into())
}

fn sniff(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if data.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

async fn bounded(mut response: reqwest::Response, limit: usize) -> Result<Bytes, ()> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes.into())
}

async fn download(raw: &str, limit: usize) -> Result<(Bytes, String), ()> {
    use crate::accounts::openai_ws::Destination;
    let mut url = Url::parse(raw).map_err(|_| ())?;
    for _ in 0..10 {
        if !matches!(url.scheme(), "https" | "http")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(());
        }
        let dest = Destination::public_image(url);
        let addresses = dest.addresses().await?;
        let host = dest.url.host_str().ok_or(())?.trim_matches(['[', ']']);
        let client = Client::builder()
            .no_proxy()
            .resolve_to_addrs(host, &addresses)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| ())?;
        let resp = client.get(dest.url.clone()).send().await.map_err(|_| ())?;
        if resp.status().is_redirection() {
            url = dest
                .url
                .join(
                    resp.headers()
                        .get(header::LOCATION)
                        .ok_or(())?
                        .to_str()
                        .map_err(|_| ())?,
                )
                .map_err(|_| ())?;
            continue;
        }
        if !resp.status().is_success() {
            return Err(());
        }
        let mime = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|s| s.to_str().ok())
            .and_then(|s| s.split(';').next())
            .map(str::trim)
            .filter(|s| s.starts_with("image/"))
            .map(str::to_owned);
        let bytes = bounded(resp, limit).await?;
        let mime = mime.unwrap_or_else(|| sniff(&bytes).unwrap_or("image/png").into());
        return Ok((bytes, mime));
    }
    Err(())
}
