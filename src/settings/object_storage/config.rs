use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct S3 {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub access_key_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub secret_access_key: String,
    pub force_path_style: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Image {
    pub enabled: bool,
    pub reuse_backup_s3: bool,
    pub public_base_url: String,
    pub presign_expiry_hours: i64,
    pub max_download_bytes: i64,
    #[serde(flatten)]
    pub(super) s3: S3,
}

const MAX_DOWNLOAD: i64 = 32 << 20;
impl Default for Image {
    fn default() -> Self {
        Self {
            enabled: false,
            reuse_backup_s3: false,
            public_base_url: String::new(),
            presign_expiry_hours: 24,
            max_download_bytes: MAX_DOWNLOAD,
            s3: S3 {
                region: "auto".into(),
                prefix: "images/".into(),
                ..S3::default()
            },
        }
    }
}

impl Image {
    pub(crate) fn deployment<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let fields =
            Option::<serde_json::Map<String, serde_json::Value>>::deserialize(deserializer)?
                .unwrap_or_default();
        let mut cfg = serde_json::to_value(Self::default()).map_err(serde::de::Error::custom)?;
        cfg.as_object_mut().expect("image settings object").extend(
            fields
                .into_iter()
                .filter(|(name, value)| name != "reuse_backup_s3" && !value.is_null()),
        );
        serde_json::from_value(cfg)
            .map_err(|_| serde::de::Error::custom("invalid image storage configuration"))
    }

    pub(super) fn normalize(&mut self) {
        let cfg = &mut self.s3;
        for field in [
            &mut cfg.bucket,
            &mut cfg.endpoint,
            &mut cfg.region,
            &mut cfg.access_key_id,
            &mut cfg.secret_access_key,
            &mut cfg.prefix,
        ] {
            *field = field.trim().to_owned();
        }
        self.public_base_url = self
            .public_base_url
            .trim()
            .strip_suffix('/')
            .unwrap_or(self.public_base_url.trim())
            .trim()
            .to_owned();
        if cfg.region.is_empty() {
            cfg.region = "auto".into();
        }
        if cfg.prefix.is_empty() {
            cfg.prefix = "images/".into();
        } else if !cfg.prefix.ends_with('/') {
            cfg.prefix.push('/');
        }
        if self.presign_expiry_hours <= 0 {
            self.presign_expiry_hours = 24;
        }
        if self.max_download_bytes <= 0 {
            self.max_download_bytes = MAX_DOWNLOAD;
        }
    }

    pub(crate) fn apply_env(&mut self, get: impl Fn(&str) -> Option<String>) -> anyhow::Result<()> {
        for (name, field) in [
            ("ENDPOINT", &mut self.s3.endpoint),
            ("REGION", &mut self.s3.region),
            ("BUCKET", &mut self.s3.bucket),
            ("PREFIX", &mut self.s3.prefix),
            ("ACCESS_KEY_ID", &mut self.s3.access_key_id),
            ("SECRET_ACCESS_KEY", &mut self.s3.secret_access_key),
            ("PUBLIC_BASE_URL", &mut self.public_base_url),
        ] {
            if let Some(value) = get(&format!("IMAGE_STORAGE_{name}")) {
                *field = value;
            }
        }
        for (name, field) in [
            ("IMAGE_STORAGE_ENABLED", &mut self.enabled),
            (
                "IMAGE_STORAGE_FORCE_PATH_STYLE",
                &mut self.s3.force_path_style,
            ),
        ] {
            if let Some(raw) = get(name) {
                *field = crate::gemini_config::parse_switch(&raw, name)?;
            }
        }
        for (name, field) in [
            (
                "IMAGE_STORAGE_PRESIGN_EXPIRY_HOURS",
                &mut self.presign_expiry_hours,
            ),
            (
                "IMAGE_STORAGE_MAX_DOWNLOAD_BYTES",
                &mut self.max_download_bytes,
            ),
        ] {
            if let Some(raw) = get(name) {
                *field = raw.parse().map_err(|_| anyhow::anyhow!("invalid {name}"))?;
            }
        }
        Ok(())
    }

    pub(super) fn clear_inherited(&mut self) {
        self.s3.endpoint.clear();
        self.s3.region.clear();
        self.s3.access_key_id.clear();
        self.s3.secret_access_key.clear();
        self.s3.force_path_style = false;
    }

    pub(super) fn inherit(&mut self, backup: S3) {
        let bucket = std::mem::take(&mut self.s3.bucket);
        let prefix = std::mem::take(&mut self.s3.prefix);
        self.s3 = backup;
        if !bucket.is_empty() {
            self.s3.bucket = bucket;
        }
        self.s3.prefix = prefix;
    }
}
