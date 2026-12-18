use super::{Error, Result, crypto};
use crate::{Store, gemini_config::GeminiOAuth};
mod discovery;
mod exchange;
mod refresh;
pub(super) use discovery::project as discover_project;
pub(super) use refresh::rotate;
const LOCAL_CALLBACK: &str = "http://localhost:1455/auth/callback";
const CLI_CALLBACK: &str = "https://codeassist.google.com/authcode";
pub(crate) fn canonical_quota_tier(raw: &str) -> Option<&'static str> {
    ["ai_studio", "google_one", "code_assist"]
        .iter()
        .find_map(|mode| discovery::tier(mode, raw))
}

pub(crate) fn quota_tier(
    store: &Store,
    id: &str,
    kind: &str,
    envelope: &[u8],
) -> Result<&'static str> {
    let private = crypto::open(&store.1, id, envelope)?;
    let text = |name: &str| {
        private
            .credentials
            .get(name)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
    };
    let mode = if kind == "oauth" && text("oauth_type").is_empty() && !text("project_id").is_empty()
    {
        "code_assist".to_owned()
    } else if kind == "oauth" {
        text("oauth_type").to_ascii_lowercase()
    } else {
        String::new()
    };
    let raw = text("tier_id");
    Ok(match mode.as_str() {
        "google_one" => discovery::tier(&mode, raw).unwrap_or("google_one_free"),
        "code_assist" => discovery::tier(&mode, raw).unwrap_or("gcp_standard"),
        "ai_studio" => discovery::tier(&mode, raw).unwrap_or("aistudio_free"),
        _ => canonical_quota_tier(raw).unwrap_or("aistudio_free"),
    })
}

struct ClientRegistration<'a> {
    id: &'a str,
    secret: &'a str,
    callback: &'static str,
}

struct Config {
    custom_id: String,
    custom_secret: String,
    cli_id: String,
    cli_secret: String,
    scopes: String,
}

impl Config {
    fn load(file: &GeminiOAuth) -> Self {
        let read = |key: &str, fallback: &str| {
            std::env::var(key)
                .ok()
                .filter(|raw| !raw.is_empty())
                .as_deref()
                .unwrap_or(fallback)
                .trim()
                .to_owned()
        };
        Self {
            custom_id: read("GEMINI_OAUTH_CLIENT_ID", &file.client_id),
            custom_secret: read("GEMINI_OAUTH_CLIENT_SECRET", &file.client_secret),
            cli_id: read("GEMINI_CLI_OAUTH_CLIENT_ID", ""),
            cli_secret: read("GEMINI_CLI_OAUTH_CLIENT_SECRET", ""),
            scopes: read("GEMINI_OAUTH_SCOPES", &file.scopes),
        }
    }
    fn studio_enabled(&self) -> bool {
        !self.custom_id.is_empty()
            && !self.custom_secret.is_empty()
            && self.custom_id != self.cli_id
    }
    fn client(&self, mode: &str) -> Result<ClientRegistration<'_>> {
        if mode == "ai_studio" {
            if self.studio_enabled() {
                return Ok(ClientRegistration {
                    id: &self.custom_id,
                    secret: &self.custom_secret,
                    callback: LOCAL_CALLBACK,
                });
            }
            if self.custom_id.is_empty() != self.custom_secret.is_empty() {
                return Err(Error::Bad(
                    "Failed to generate auth URL: OAuth client not configured: please set both client_id and client_secret (or leave both empty to use the built-in Gemini CLI client)",
                ));
            }
        }
        if (mode != "ai_studio" || self.custom_id.is_empty())
            && (self.cli_id.is_empty() || self.cli_secret.is_empty())
        {
            return Err(Error::Bad(
                "Failed to generate auth URL: built-in Gemini CLI OAuth client is not configured; set GEMINI_CLI_OAUTH_CLIENT_ID and GEMINI_CLI_OAUTH_CLIENT_SECRET or provide a custom OAuth client",
            ));
        }
        if mode == "ai_studio" {
            return Err(Error::Bad(
                "Failed to generate auth URL: AI Studio OAuth requires a custom OAuth Client (GEMINI_OAUTH_CLIENT_ID / GEMINI_OAUTH_CLIENT_SECRET). If you don't want to configure an OAuth client, please use an AI Studio API Key account instead",
            ));
        }
        Ok(ClientRegistration {
            id: &self.cli_id,
            secret: &self.cli_secret,
            callback: CLI_CALLBACK,
        })
    }
}
