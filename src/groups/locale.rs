use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Text {
    #[serde(
        deserialize_with = "crate::proxies::null_default",
        skip_serializing_if = "String::is_empty"
    )]
    pub name: String,
    #[serde(
        deserialize_with = "crate::proxies::null_default",
        skip_serializing_if = "String::is_empty"
    )]
    pub description: String,
}

pub(super) fn translation<'a>(
    header: &str,
    translations: &'a BTreeMap<String, Text>,
) -> Option<&'a Text> {
    let mut best = String::new();
    let mut quality = 0.;
    for part in header.split(',') {
        let (tag, params) = part.split_once(';').unwrap_or((part, ""));
        let q = params
            .trim()
            .strip_prefix("q=")
            .map(|q| q.trim().parse::<f64>().ok())
            .unwrap_or(Some(1.));
        if let Some(q) = q
            && q > quality
            && !matches!(tag.trim(), "" | "*")
        {
            best = tag.trim().replace('_', "-");
            quality = q;
        }
    }
    if best.is_empty() {
        return None;
    }
    for tag in [&*best, best.split('-').next()?] {
        let canonical = canonical(tag);
        if let Some(t) = translations.get(&canonical).or_else(|| {
            translations
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&canonical))
                .map(|(_, v)| v)
        }) {
            return Some(t);
        }
    }
    None
}

pub(super) fn canonical(tag: &str) -> String {
    let mut ext = false;
    tag.split('-')
        .enumerate()
        .map(|(i, s)| {
            let mut s = s.to_ascii_lowercase();
            if i > 0 && !ext {
                match s.len() {
                    1 => ext = true,
                    2 => s.make_ascii_uppercase(),
                    4 => {
                        if let Some(c) = s.get_mut(0..1) {
                            c.make_ascii_uppercase()
                        }
                    }
                    _ => (),
                }
            }
            s
        })
        .collect::<Vec<_>>()
        .join("-")
}

pub(crate) fn localized_name(
    header: &str,
    raw: &str,
    fallback: String,
) -> serde_json::Result<String> {
    let texts = serde_json::from_str(raw)?;
    Ok(translation(header, &texts)
        .filter(|t| !t.name.is_empty())
        .map_or(fallback, |t| t.name.clone()))
}
