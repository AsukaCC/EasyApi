use super::Error;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    ImageReader,
    codecs::jpeg::JpegEncoder,
    imageops::{FilterType, resize},
};
use sha2::{Digest, Sha256};
use std::io::Cursor;

const TARGET: usize = 20 * 1024;

pub(super) enum Avatar {
    Clear,
    Save {
        provider: &'static str,
        url: String,
        mime: String,
        bytes: i64,
        sha: String,
    },
}

impl Avatar {
    pub(super) fn parse(raw: String) -> Result<Self, Error> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(Self::Clear);
        }
        let Some(data) = raw.strip_prefix("data:") else {
            let url = reqwest::Url::parse(raw).map_err(|_| Error::AvatarInvalid)?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.has_host()
                || !raw
                    .split_once(':')
                    .is_some_and(|(_, s)| s.starts_with("//") && !s.starts_with("///"))
                || raw.contains(['\\', '\r', '\n', '\t'])
            {
                return Err(Error::AvatarInvalid);
            }
            return Ok(Self::Save {
                provider: "remote_url",
                url: raw.into(),
                mime: String::new(),
                bytes: 0,
                sha: String::new(),
            });
        };
        let (meta, encoded) = data.split_once(',').ok_or(Error::AvatarInvalid)?;
        let (mime, encoding) = meta.trim().rsplit_once(';').ok_or(Error::AvatarInvalid)?;
        if !encoding.eq_ignore_ascii_case("base64") {
            return Err(Error::AvatarInvalid);
        }
        let mut mime = mime.trim().to_owned();
        if !mime.to_ascii_lowercase().starts_with("image/") {
            return Err(Error::AvatarNotImage);
        }
        let mut content = STANDARD
            .decode(encoded.trim().replace(['\r', '\n'], ""))
            .map_err(|_| Error::AvatarInvalid)?;
        if content.len() > 100 * 1024 {
            return Err(Error::AvatarTooLarge);
        }
        let url = if content.len() > TARGET {
            content = compress(&content)?;
            mime = "image/jpeg".into();
            format!("data:image/jpeg;base64,{}", STANDARD.encode(&content))
        } else {
            raw.into()
        };
        Ok(Self::Save {
            provider: "inline",
            url,
            mime,
            bytes: content.len() as i64,
            sha: hex::encode(Sha256::digest(&content)),
        })
    }
}

fn compress(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| Error::AvatarInvalid)?;
    let (width, height) = reader.into_dimensions().map_err(|_| Error::AvatarInvalid)?;
    if u64::from(width) * u64::from(height) > 16_777_216 {
        return Err(Error::AvatarTooLarge);
    }
    let rgba = image::load_from_memory(bytes)
        .map_err(|_| Error::AvatarInvalid)?
        .to_rgba8();
    let rgb = image::RgbImage::from_fn(width, height, |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let white =
            |v| ((u16::from(v) * u16::from(a) + 255 * u16::from(255 - a) + 127) / 255) as u8;
        image::Rgb([white(r), white(g), white(b)])
    });
    for percent in [100, 92, 84, 76, 68, 60, 52, 44, 36] {
        let scaled = resize(
            &rgb,
            (width * percent / 100).max(1),
            (height * percent / 100).max(1),
            FilterType::CatmullRom,
        );
        for quality in [88, 80, 72, 64, 56, 48, 40, 32] {
            let mut jpeg = Vec::new();
            JpegEncoder::new_with_quality(&mut jpeg, quality)
                .encode_image(&scaled)
                .map_err(|_| Error::AvatarInvalid)?;
            if jpeg.len() <= TARGET {
                return Ok(jpeg);
            }
        }
    }
    Err(Error::AvatarTooLarge)
}
