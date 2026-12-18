use super::{Changes, Error};
use crate::Store;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::collections::{HashMap, hash_map::Entry};

const ENABLED: &str = "login_agreement_enabled";
const MODE: &str = "login_agreement_mode";
const DATE: &str = "login_agreement_updated_at";
const DOCS: &str = "login_agreement_documents";
const DEFAULT_DATE: &str = "2026-03-31";

impl Store {
    pub const LOGIN_AGREEMENT_KEYS: [&'static str; 4] = [ENABLED, MODE, DATE, DOCS];
}

#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Document {
    #[serde(deserialize_with = "null_string")]
    id: String,
    #[serde(deserialize_with = "null_string")]
    title: String,
    #[serde(deserialize_with = "null_string")]
    content_md: String,
}

fn null_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

fn defaults() -> Vec<Document> {
    [
        ("terms", "服务条款"),
        ("usage-policy", "使用政策"),
        ("supported-regions", "支持的国家和地区"),
        ("service-specific-terms", "服务特定条款"),
    ]
    .into_iter()
    .map(|(id, title)| Document {
        id: id.into(),
        title: title.into(),
        content_md: String::new(),
    })
    .collect()
}

fn document_id(raw: &str) -> String {
    let mut id = String::new();
    for ch in raw.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            id.push(ch);
        } else if matches!(ch, '-' | '_' | ' ' | '.' | '/')
            && !id.is_empty()
            && !id.ends_with(['-', '_'])
        {
            id.push(if ch == '_' { '_' } else { '-' });
        }
    }
    id.truncate(id.trim_end_matches(['-', '_']).len());
    id
}

fn normalize<'a>(entries: impl Iterator<Item = (usize, &'a Document)>) -> Vec<Document> {
    let mut next_suffix = HashMap::<String, usize>::new();
    let mut docs = Vec::new();
    for (index, doc) in entries {
        let title = doc.title.trim();
        let content = doc.content_md.trim();
        if title.is_empty() && content.is_empty() {
            continue;
        }
        let mut id = document_id(&doc.id);
        if id.is_empty() {
            let digest = Sha256::digest(format!("{index}:{title}:{content}").as_bytes());
            id = hex::encode(&digest[..6]);
        }
        // A submitted ID may itself occupy a generated suffix (e.g. "terms-2").
        let mut suffix = *next_suffix.get(&id).unwrap_or(&1);
        let base = id;
        let id = loop {
            let candidate = if suffix == 1 {
                base.clone()
            } else {
                format!("{base}-{suffix}")
            };
            suffix += 1;
            if let Entry::Vacant(entry) = next_suffix.entry(candidate.clone()) {
                entry.insert(2);
                next_suffix.insert(base, suffix);
                break candidate;
            }
        };
        docs.push(Document {
            id,
            title: title.into(),
            content_md: content.into(),
        });
    }
    docs
}

#[derive(Serialize)]
pub(super) struct Settings {
    login_agreement_enabled: bool,
    login_agreement_mode: &'static str,
    login_agreement_updated_at: String,
    login_agreement_documents: Vec<Document>,
}

impl Settings {
    pub(super) fn revision(&self) -> Result<String, Error> {
        // The Go service hashes struct fields in declaration order, using encoding/json's HTML escaping.
        #[derive(Serialize)]
        struct Payload<'a> {
            updated_at: &'a str,
            documents: &'a [Document],
        }
        let raw = serde_json::to_string(&Payload {
            updated_at: &self.login_agreement_updated_at,
            documents: &self.login_agreement_documents,
        })
        .map_err(|_| Error::Unavailable)?;
        let escaped = raw
            .replace('&', "\\u0026")
            .replace('<', "\\u003c")
            .replace('>', "\\u003e")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        Ok(hex::encode(&Sha256::digest(escaped.as_bytes())[..8]))
    }
}

pub(super) async fn read(db: &mut SqliteConnection) -> Result<Settings, Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM login_agreement_settings")
            .fetch_all(db)
            .await?;
    let rows: HashMap<_, _> = rows.into_iter().collect();
    let raw = |key| rows.get(key).map(String::as_str).unwrap_or_default();
    let stored: Vec<Option<Document>> = serde_json::from_str(raw(DOCS)).unwrap_or_default();
    let docs = normalize(
        stored
            .iter()
            .enumerate()
            .filter_map(|(i, doc)| Some((i, doc.as_ref()?))),
    );
    let date = raw(DATE).trim();
    Ok(Settings {
        login_agreement_enabled: raw(ENABLED) == "true",
        login_agreement_mode: if raw(MODE).trim().eq_ignore_ascii_case("checkbox") {
            "checkbox"
        } else {
            "modal"
        },
        login_agreement_updated_at: if date.is_empty() { DEFAULT_DATE } else { date }.into(),
        login_agreement_documents: if docs.is_empty() { defaults() } else { docs },
    })
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Settings,
    changes: &Changes,
) -> Result<Vec<&'static str>, Error> {
    let mut updates = Vec::new();
    if let Some(enabled) = changes.login_agreement_enabled
        && enabled != before.login_agreement_enabled
    {
        updates.push((ENABLED, enabled.to_string()));
    }
    if let Some(raw) = changes.login_agreement_mode.as_deref() {
        let mode = raw.trim().to_ascii_lowercase();
        if !matches!(mode.as_str(), "" | "modal" | "checkbox") {
            return Err(Error::Agreement(
                "Login agreement mode must be modal or checkbox",
            ));
        }
        if !mode.is_empty() && mode != before.login_agreement_mode {
            updates.push((MODE, mode));
        }
    }
    if let Some(date) = changes.login_agreement_updated_at.as_deref().map(str::trim)
        && !date.is_empty()
        && date != before.login_agreement_updated_at
    {
        updates.push((DATE, date.to_owned()));
    }
    if let Some(entries) = &changes.login_agreement_documents {
        let entries = entries
            .iter()
            .flatten()
            .filter(|doc| !(doc.title.trim().is_empty() && doc.content_md.trim().is_empty()));
        let docs = normalize(entries.enumerate());
        for doc in &docs {
            if doc.title.is_empty() {
                return Err(Error::Agreement(
                    "Login agreement document title is required",
                ));
            }
            if doc.title.len() > 80 {
                return Err(Error::Agreement(
                    "Login agreement document title is too long (max 80 characters)",
                ));
            }
            if doc.content_md.len() > 200 * 1024 {
                return Err(Error::Agreement(
                    "Login agreement document content is too large (max 200KB)",
                ));
            }
        }
        if !docs.is_empty() && docs != before.login_agreement_documents {
            updates.push((
                DOCS,
                serde_json::to_string(&docs).map_err(|_| Error::Unavailable)?,
            ));
        }
    }
    let mut fields = Vec::new();
    for (key, raw) in updates {
        sqlx::query("INSERT INTO login_agreement_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
            .bind(key).bind(raw).execute(&mut *db).await?;
        fields.push(key);
    }
    Ok(fields)
}
