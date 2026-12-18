#[cfg(test)]
mod tests;
use super::{Catalog, Document, PINNED, PINNED_ROWS};
use crate::Store;
use anyhow::{Context, Result, ensure};
use reqwest::{Client, Proxy, Url};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

const DEFAULT_FALLBACK: &str = "./resources/model-pricing/model_prices_and_context_window.json";

#[derive(Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    #[serde(skip)]
    pub(crate) proxy_url: String,
    #[serde(skip)]
    pub(crate) allow_direct_on_error: bool,
    pub(super) data_dir: PathBuf,
    pub(super) fallback_file: PathBuf,
    pub(super) override_file: PathBuf,
    remote_url: String,
    hash_url: String,
    update_interval_hours: i64,
    hash_check_interval_minutes: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            proxy_url: String::new(),
            allow_direct_on_error: false,
            data_dir: "./data".into(),
            fallback_file: DEFAULT_FALLBACK.into(),
            override_file: PathBuf::new(),
            remote_url: concat!(
                "https://raw.githubusercontent.com/Wei-Shaw/model-price-repo/main/",
                "model_prices_and_context_window.json"
            )
            .into(),
            hash_url: concat!(
                "https://raw.githubusercontent.com/Wei-Shaw/model-price-repo/main/",
                "model_prices_and_context_window.sha256"
            )
            .into(),
            update_interval_hours: 24,
            hash_check_interval_minutes: 10,
        }
    }
}

impl Config {
    pub(crate) fn update_proxy(
        &self,
        builder: reqwest::ClientBuilder,
    ) -> Result<reqwest::ClientBuilder, &'static str> {
        if self.proxy_url.trim().is_empty() {
            return Ok(builder);
        }
        let proxy = Url::parse(&self.proxy_url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https" | "socks5" | "socks5h"))
            .and_then(|url| Proxy::all(url).ok());
        match proxy {
            Some(proxy) => Ok(builder.proxy(proxy)),
            None if self.allow_direct_on_error => Ok(builder),
            None => Err("Invalid update proxy"),
        }
    }
    pub(crate) fn apply_env(&mut self) -> Result<()> {
        if let Ok(s) = std::env::var("UPDATE_PROXY_URL") {
            self.proxy_url = s.trim().into();
        }
        if let Ok(s) = std::env::var("SECURITY_PROXY_FALLBACK_ALLOW_DIRECT_ON_ERROR") {
            self.allow_direct_on_error =
                crate::gemini_config::parse_switch(s.trim(), "proxy fallback")?;
        }
        for (key, target) in [
            ("PRICING_DATA_DIR", &mut self.data_dir),
            ("PRICING_FALLBACK_FILE", &mut self.fallback_file),
            ("PRICING_OVERRIDE_FILE", &mut self.override_file),
        ] {
            if let Some(path) = std::env::var_os(key) {
                *target = path.into();
            }
        }
        for (key, target) in [
            ("PRICING_REMOTE_URL", &mut self.remote_url),
            ("PRICING_HASH_URL", &mut self.hash_url),
        ] {
            if let Ok(s) = std::env::var(key) {
                *target = s.trim().into();
            }
        }
        for (key, target) in [
            (
                "PRICING_HASH_CHECK_INTERVAL_MINUTES",
                &mut self.hash_check_interval_minutes,
            ),
            (
                "PRICING_UPDATE_INTERVAL_HOURS",
                &mut self.update_interval_hours,
            ),
        ] {
            if let Ok(s) = std::env::var(key) {
                *target = s
                    .trim()
                    .parse()
                    .context("invalid pricing refresh interval")?;
            }
        }
        ensure!(
            std::time::Instant::now()
                .checked_add(self.period())
                .is_some(),
            "pricing refresh interval is out of range"
        );
        Ok(())
    }
    pub(crate) fn pages_dir(&self) -> PathBuf {
        self.data_dir.join("pages")
    }

    fn cache(&self) -> PathBuf {
        self.data_dir.join("model_pricing.json")
    }
    fn period(&self) -> Duration {
        let minutes = if self.hash_check_interval_minutes > 0 {
            self.hash_check_interval_minutes as u64
        } else {
            10
        };
        Duration::from_secs(minutes.saturating_mul(60))
    }
}

#[derive(Default)]
pub(crate) struct Runtime {
    active: RwLock<Option<Active>>,
}
struct Active {
    catalog: Arc<Catalog>,
    hash: [u8; 32],
    layers: [u8; 32],
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    if path.as_os_str().is_empty() {
        return Ok(None);
    }
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).context("cannot read pricing file"),
    }
}

#[derive(PartialEq)]
struct Layers {
    fallback: Option<Vec<u8>>,
    patch: Option<Vec<u8>>,
}
impl Layers {
    fn read(config: &Config) -> Result<Self> {
        Ok(Self {
            fallback: read(&config.fallback_file)?,
            patch: read(&config.override_file)?,
        })
    }
    fn fingerprint(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        for bytes in [&self.fallback, &self.patch] {
            // Distinguish an empty (invalid) file from a deleted layer.
            hash.update([u8::from(bytes.is_some())]);
            let bytes = bytes.as_deref().unwrap_or_default();
            hash.update((bytes.len() as u64).to_be_bytes());
            hash.update(bytes);
        }
        hash.finalize().into()
    }
    fn build(&self, config: &Config, base: Option<&[u8]>, initial: bool) -> Result<Catalog> {
        let empty = Document::new();
        let parse =
            |b: &[u8]| serde_json::from_slice::<Document>(b).context("invalid pricing JSON object");
        let overlay = |bytes: Option<&[u8]>| match bytes.map(parse).transpose() {
            Err(_) if initial => {
                eprintln!("Malformed initial pricing layer skipped");
                Ok(None)
            }
            result => result,
        };
        let fallback = overlay(self.fallback.as_deref())?;
        let fallback = fallback.as_ref().unwrap_or_else(|| {
            if config.fallback_file == Path::new(DEFAULT_FALLBACK) {
                &PINNED_ROWS
            } else {
                &empty
            }
        });
        let patch = overlay(self.patch.as_deref())?.unwrap_or_default();
        let main = base.map(parse).transpose()?;
        Catalog::build(main.as_ref().unwrap_or(fallback), fallback, &patch)
    }
}

impl Runtime {
    pub(crate) fn snapshot(&self) -> Arc<Catalog> {
        self.active
            .read()
            .unwrap()
            .as_ref()
            .map_or_else(|| PINNED.clone(), |a| a.catalog.clone())
    }

    fn prepare(&self, config: &Config, base: Option<&[u8]>) -> Result<Option<Active>> {
        let hash = Sha256::digest(base.unwrap_or_default()).into();
        for _ in 0..3 {
            let files = Layers::read(config)?;
            let layers = files.fingerprint();
            if self
                .active
                .read()
                .unwrap()
                .as_ref()
                .is_some_and(|a| a.hash == hash && a.layers == layers)
            {
                return Ok(None);
            }
            let catalog =
                Arc::new(files.build(config, base, self.active.read().unwrap().is_none())?);
            if files == Layers::read(config)? {
                return Ok(Some(Active {
                    catalog,
                    hash,
                    layers,
                }));
            }
        }
        anyhow::bail!("pricing files changed during reload")
    }

    pub(super) fn load_local(&self, config: &Config) -> Result<()> {
        let base = read(&config.cache())?;
        if base.is_none()
            && self
                .active
                .read()
                .unwrap()
                .as_ref()
                .is_some_and(|a| a.hash != <[u8; 32]>::from(Sha256::digest([])))
        {
            anyhow::bail!("pricing cache no longer available");
        }
        if let Some(next) = self.prepare(config, base.as_deref())? {
            *self.active.write().unwrap() = Some(next);
        }
        Ok(())
    }
}

fn atomic_write(path: &Path, body: &[u8]) -> Result<()> {
    let parent = path.parent().context("missing pricing directory")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(body)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

async fn fetch(store: &Store, raw: &str, seconds: u64) -> Result<Vec<u8>> {
    let policy = &store.8.url_allowlist;
    let config = &store.8.pricing;
    let mut url = policy.pricing_url(raw).context("invalid pricing URL")?;
    let transfer = async {
        for _ in 0..10 {
            let builder = Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none());
            let builder = config.update_proxy(builder).map_err(anyhow::Error::msg)?;
            let client =
                crate::accounts::check_destination(builder, &url, policy.allow_private_hosts)
                    .await
                    .map_err(|_| anyhow::anyhow!("unavailable pricing host"))?
                    .build()?;
            let response = client.get(url.clone()).send().await?;
            if response.status().is_redirection() {
                let target = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .context("invalid pricing redirect")?;
                url = policy
                    .pricing_url(url.join(target)?.as_str())
                    .context("invalid pricing redirect host")?;
                continue;
            }
            ensure!(
                response.status() == reqwest::StatusCode::OK,
                "pricing request failed"
            );
            return Ok(response.bytes().await?.to_vec());
        }
        anyhow::bail!("too many pricing redirects")
    };
    tokio::time::timeout(Duration::from_secs(seconds), transfer).await?
}

impl Runtime {
    fn cache_download(&self, config: &Config, body: Vec<u8>) -> Result<()> {
        let next = self.prepare(config, Some(&body))?;
        let hash = hex::encode(Sha256::digest(&body));
        if atomic_write(&config.cache(), &body).is_err()
            || atomic_write(
                &config.data_dir.join("model_pricing.sha256"),
                format!("{hash}\n").as_bytes(),
            )
            .is_err()
        {
            eprintln!("Pricing snapshot loaded; disk cache write failed");
        }
        if let Some(next) = next {
            *self.active.write().unwrap() = Some(next);
        }
        Ok(())
    }
}

impl Store {
    async fn load_price_files(&self, custom_only: bool) -> Result<()> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            let cfg = &store.8.pricing;
            let runtime = &store.8.price_catalog;
            if custom_only {
                let layers = Layers::read(cfg)?.fingerprint();
                if runtime
                    .active
                    .read()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|a| a.layers == layers)
                {
                    return Ok(());
                }
            }
            runtime.load_local(cfg)
        })
        .await?
    }

    async fn sync_price_mirror(&self, force: bool) -> Result<()> {
        let cfg = &self.8.pricing;
        if cfg.remote_url.trim().is_empty() {
            return Ok(());
        }
        if !force {
            if !cfg.hash_url.trim().is_empty() {
                let bytes = fetch(self, &cfg.hash_url, 10).await?;
                let remote = std::str::from_utf8(&bytes)?
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                if self
                    .8
                    .price_catalog
                    .active
                    .read()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|a| remote.eq_ignore_ascii_case(&hex::encode(a.hash)))
                {
                    return Ok(());
                }
            } else if let Ok(info) = tokio::fs::metadata(cfg.cache()).await
                && let Ok(age) = info.modified()?.elapsed()
                && cfg.update_interval_hours >= 0
                && age.as_secs() <= (cfg.update_interval_hours as u64).saturating_mul(3600)
            {
                return Ok(());
            }
        }
        let body = fetch(self, &cfg.remote_url, 30).await?;
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            store.8.price_catalog.cache_download(&store.8.pricing, body)
        })
        .await?
    }

    pub async fn initialize_model_prices(&self) {
        let cached = tokio::fs::metadata(self.8.pricing.cache()).await.is_ok();
        if cached && self.load_price_files(false).await.is_ok() {
            return;
        }
        if !self.8.pricing.remote_url.is_empty() && self.sync_price_mirror(true).await.is_ok() {
            return;
        }
        let store = self.clone();
        let fallback = tokio::task::spawn_blocking(move || -> Result<()> {
            let cfg = &store.8.pricing;
            let runtime = &store.8.price_catalog;
            if let Some(body) = read(&cfg.fallback_file)? {
                runtime.cache_download(cfg, body)?;
            } else if let Some(next) = runtime.prepare(cfg, None)? {
                *runtime.active.write().unwrap() = Some(next);
            }
            Ok(())
        })
        .await;
        if !matches!(fallback, Ok(Ok(()))) {
            let mut active = self.8.price_catalog.active.write().unwrap();
            if active.is_none() {
                *active = Some(Active {
                    catalog: Default::default(),
                    hash: Sha256::digest([]).into(),
                    layers: [0; 32],
                });
            }
            eprintln!("Could not load configured pricing catalog");
        }
    }

    pub async fn run_model_price_refresh(&self) {
        let cfg = &self.8.pricing;
        if cfg.remote_url.trim().is_empty()
            && cfg.fallback_file.as_os_str().is_empty()
            && cfg.override_file.as_os_str().is_empty()
        {
            return;
        }
        let mut timer = tokio::time::interval(cfg.period());
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            timer.tick().await;
            if self.sync_price_mirror(false).await.is_err() {
                eprintln!("Pricing mirror refresh deferred");
            }
            if self.load_price_files(true).await.is_err() {
                eprintln!("Pricing file reload deferred");
            }
        }
    }
}
