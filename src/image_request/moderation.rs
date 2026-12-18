//! Hash the same ordered, deduplicated image URLs as the legacy moderation input.
//! Uploaded files only need a full Base64 allocation when selected for classification.
use super::{Body, Endpoint, ImageRequest, string_field};
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::{borrow::Cow, collections::HashSet};

pub(crate) enum Media<'a> {
    Url(Cow<'a, str>),
    Upload(&'a str, &'a [u8]),
}
impl Media<'_> {
    fn digest(&self) -> [u8; 32] {
        match self {
            Self::Url(s) => Sha256::digest(s.as_bytes()).into(),
            Self::Upload(mime, data) => {
                let mut h = Sha256::new();
                h.update(b"data:");
                h.update(mime);
                h.update(b";base64,");
                let mut buf = [0u8; 4096];
                for chunk in data.chunks(3072) {
                    let n = STANDARD
                        .encode_slice(chunk, &mut buf)
                        .expect("aligned Base64 buffer");
                    h.update(&buf[..n]);
                }
                h.finalize().into()
            }
        }
    }
    pub(crate) fn url(&self) -> Cow<'_, str> {
        match self {
            Self::Url(s) => Cow::Borrowed(s),
            Self::Upload(mime, data) => {
                let mut url = format!("data:{mime};base64,");
                STANDARD.encode_string(data, &mut url);
                Cow::Owned(url)
            }
        }
    }
}
impl ImageRequest {
    pub(crate) fn audit_media(&self, text: &str) -> ([u8; 32], Option<Media<'_>>) {
        if self.grok {
            return select_media(text, self.grok_media());
        }
        let mut images = vec![];
        match &self.body {
            Body::Json(body) if self.endpoint == Endpoint::Edits => {
                for image in body
                    .get("images")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .chain(body.get("mask"))
                    .chain(body.get("markup"))
                {
                    let url = string_field(image.get("image_url"));
                    if ["http://", "https://", "data:"]
                        .iter()
                        .any(|prefix| url.starts_with(prefix))
                    {
                        images.push(Media::Url(url));
                    }
                }
            }
            Body::Form(parts) => {
                for role in ["image", "mask", "markup"] {
                    let mut matches = parts.iter().filter(|p| p.audit_role == Some(role));
                    if role == "image" {
                        images.extend(matches.filter_map(|p| p.audit_media()));
                    } else if let Some(p) = matches.next_back() {
                        images.extend(p.audit_media());
                    }
                }
            }
            _ => {}
        }
        select_media(text, images)
    }
}

pub(crate) fn select_media<'a>(
    text: &str,
    mut images: Vec<Media<'a>>,
) -> ([u8; 32], Option<Media<'a>>) {
    let mut digest = Sha256::new();
    digest.update(b"text:");
    digest.update(text);
    let mut seen = HashSet::new();
    images.retain(|image| {
        let hash = image.digest();
        if !seen.insert(hash) {
            return false;
        }
        digest.update(b"\nimage:");
        digest.update(hex::encode(hash));
        true
    });
    let selected = if images.is_empty() {
        None
    } else {
        let index = getrandom::u64().map_or(0, |n| (n % images.len() as u64) as usize);
        Some(images.swap_remove(index))
    };
    (digest.finalize().into(), selected)
}
