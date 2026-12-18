use super::{Error, Result, crypto, dto};
use crate::auth::keys::Keys;
use axum::http::StatusCode;
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;

pub(super) const IGNORE_DEFAULT_TIER: &str = "openai_ignore_default_service_tier_downgrade";

pub(super) fn custom_endpoint(credentials: &dto::Object) -> bool {
    credentials
        .get("base_url")
        .and_then(Value::as_str)
        .and_then(|url| reqwest::Url::parse(url.trim()).ok())
        .is_some_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some_and(|host| {
                    !host.trim_end_matches('.').is_empty()
                        && !host
                            .trim_end_matches('.')
                            .eq_ignore_ascii_case("api.openai.com")
                })
        })
}

pub(super) fn validate_tier(
    platform: &str,
    kind: &str,
    credentials: &dto::Object,
    extra: &dto::Object,
) -> Result<()> {
    if let Some(v) = extra.get(IGNORE_DEFAULT_TIER)
        && (platform != "openai"
            || kind != "apikey"
            || !v.is_boolean()
            || (v == true && !custom_endpoint(credentials)))
    {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "OPENAI_SERVICE_TIER_SETTING_INVALID",
            "ignoring default tier requires an OpenAI API key with a custom base URL and a boolean value",
        ));
    }
    Ok(())
}

pub(super) const MODE: &str = "openai_responses_mode";
pub(super) const LONG_CONTEXT: &str = "openai_long_context_billing_enabled";

pub(super) fn billing_flag(value: &Value) -> Result<bool> {
    value.as_bool().ok_or(Error::ProxyFailure(
        StatusCode::BAD_REQUEST,
        "OPENAI_LONG_CONTEXT_BILLING_INVALID",
        "openai_long_context_billing_enabled must be a boolean",
    ))
}

pub(super) fn prepare_billing_flag(platform: &str, extra: &mut Option<dto::Object>) -> Result<()> {
    if platform == "openai" {
        let value = extra
            .get_or_insert_with(Map::new)
            .entry(LONG_CONTEXT)
            .or_insert(Value::Bool(false));
        billing_flag(value)?;
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Changes {
    capabilities: Option<Value>,
    mode: Option<Value>,
    long_context: Option<bool>,
    integrity: Option<Value>,
    ignore_default_tier: Option<bool>,
    reset: dto::Object,
}
impl Changes {
    pub fn decode(&mut self, field: &str, mut map: Map<String, Value>) -> Result<()> {
        if field == "credentials" {
            if let Some(v) = map.remove(dto::OPENAI_CAPABILITIES) {
                let invalid = || {
                    Error::ProxyFailure(
                        StatusCode::BAD_REQUEST,
                        "OPENAI_ENDPOINT_CAPABILITIES_INVALID",
                        "openai_capabilities must contain chat_completions, embeddings, or both",
                    )
                };
                self.capabilities = Some(if v.is_null() {
                    Value::Null
                } else {
                    let values = v.as_array().ok_or_else(invalid)?;
                    let mut chat = false;
                    let mut embeddings = false;
                    for name in values {
                        match name.as_str() {
                            Some("chat_completions") => chat = true,
                            Some("embeddings") => embeddings = true,
                            _ => return Err(invalid()),
                        }
                    }
                    match (chat, embeddings) {
                        (true, true) => Value::Null,
                        (true, false) => json!(["chat_completions"]),
                        (false, true) => json!(["embeddings"]),
                        (false, false) => return Err(invalid()),
                    }
                });
            }
        } else if let Some(v) = map.remove(MODE) {
            self.mode = Some(match v.as_str() {
                Some("auto") => Value::Null,
                Some("force_responses" | "force_chat_completions") => v,
                None if v.is_null() => Value::Null,
                _ => {
                    return Err(Error::ProxyFailure(
                        StatusCode::BAD_REQUEST,
                        "OPENAI_RESPONSES_MODE_INVALID",
                        "openai_responses_mode must be auto, force_responses, force_chat_completions, or null",
                    ));
                }
            });
        }
        if field == "extra"
            && let Some(value) = map.remove(LONG_CONTEXT)
        {
            self.long_context = Some(billing_flag(&value)?);
        }
        if field == "extra"
            && let Some(value) = map.remove(IGNORE_DEFAULT_TIER)
        {
            self.ignore_default_tier = Some(
                value
                    .as_bool()
                    .ok_or(Error::Bad("Invalid OpenAI tier setting"))?,
            );
        }
        if field == "extra" {
            if map.contains_key(super::protection::INTEGRITY_MODE) {
                super::protection::validate_integrity(Some(&map))
                    .map_err(super::protection::invalid_integrity)?;
                self.integrity = map.remove(super::protection::INTEGRITY_MODE);
            }
            for key in super::openai_quota::options::KEYS {
                if let Some(v) = map.remove(key) {
                    self.reset.insert(key.into(), v);
                }
            }
        }
        if !map.is_empty() {
            return Err(Error::Bad("Unsupported bulk account update fields"));
        }
        Ok(())
    }

    pub fn requested(&self) -> bool {
        self.integrity.is_some()
            || self.capabilities.is_some()
            || self.mode.is_some()
            || self.long_context.is_some()
            || self.ignore_default_tier.is_some()
            || !self.reset.is_empty()
    }

    pub fn normalize(&mut self) -> Result<()> {
        if self
            .capabilities
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|v| v.first())
            .and_then(Value::as_str)
            == Some("embeddings")
        {
            if self.mode.as_ref().is_some_and(Value::is_string) {
                return Err(Error::ProxyFailure(
                    StatusCode::BAD_REQUEST,
                    "OPENAI_RESPONSES_MODE_INVALID",
                    "a forced Responses route requires the chat_completions endpoint capability",
                ));
            }
            self.mode = Some(Value::Null);
        }
        Ok(())
    }

    pub async fn apply(
        &self,
        db: &mut SqliteConnection,
        keys: &Keys,
        ids: &[String],
        other_fields: bool,
    ) -> Result<usize> {
        let mut inherited = 0;
        let mut seen = std::collections::HashMap::new();
        for raw in ids {
            let invalid = |message| Error::BulkOpenAITarget(raw.clone(), message);
            let id = crate::proxies::database_uuid(raw)
                .ok_or_else(|| invalid("account does not exist"))?
                .to_string();
            if let Some(&shadow) = seen.get(&id) {
                inherited +=
                    usize::from(shadow && self.long_context.is_some() && self.integrity.is_none());
                continue;
            }
            let (platform,kind,shadow,envelope):(String,String,bool,Vec<u8>)=sqlx::query_as("SELECT a.platform,a.account_type,a.parent_account_id IS NOT NULL AND a.quota_dimension='spark',d.envelope FROM managed_upstream_accounts a JOIN upstream_account_data d ON a.id=d.account_id WHERE a.id=? AND a.deleted_at IS NULL")
                .bind(&id).fetch_optional(&mut *db).await?.ok_or_else(||invalid("account does not exist"))?;
            seen.insert(id.clone(), shadow);
            if self.integrity.is_some() && platform != "openai" {
                return Err(invalid("request integrity requires an OpenAI account"));
            }
            if self.long_context.is_some()
                && (platform != "openai"
                    || !matches!(kind.as_str(), "oauth" | "setup-token" | "apikey"))
            {
                return Err(invalid(
                    "long-context billing requires an OpenAI OAuth, setup-token, or API-key account",
                ));
            }
            if (self.capabilities.is_some()
                || self.mode.is_some()
                || self.ignore_default_tier.is_some())
                && (platform != "openai" || kind != "apikey")
            {
                return Err(invalid(
                    "endpoint capabilities and Responses routing require an OpenAI API-key account",
                ));
            }
            if shadow && !self.reset.is_empty() {
                return Err(invalid(
                    "automatic reset requires an OpenAI OAuth parent account",
                ));
            }
            if shadow && self.long_context.is_some() {
                if self.integrity.is_none() {
                    inherited += 1;
                    continue;
                }
            }
            let mut private = crypto::open(keys, &id, &envelope)?;
            if !self.reset.is_empty() {
                super::openai_quota::options::merge(
                    &platform,
                    &kind,
                    shadow,
                    private.extra.get_or_insert_with(Map::new),
                    &mut self.reset.clone(),
                )?;
            }
            if let Some(enabled) = self.ignore_default_tier {
                if enabled && !custom_endpoint(&private.credentials) {
                    return Err(invalid(
                        "ignoring default tier requires a custom OpenAI API endpoint",
                    ));
                }
                private
                    .extra
                    .get_or_insert_with(Map::new)
                    .insert(IGNORE_DEFAULT_TIER.into(), enabled.into());
            }
            if let Some(mode) = &self.integrity {
                let extra = private.extra.get_or_insert_with(Map::new);
                if mode.is_null() {
                    extra.remove(super::protection::INTEGRITY_MODE);
                } else {
                    extra.insert(super::protection::INTEGRITY_MODE.into(), mode.clone());
                }
            }
            if let Some(enabled) = self.long_context.filter(|_| !shadow) {
                private
                    .extra
                    .get_or_insert_with(Map::new)
                    .insert(LONG_CONTEXT.into(), enabled.into());
                propagate(db, keys, &id, enabled).await?;
            }
            let tag = if let Some(value) = &self.capabilities {
                private
                    .credentials
                    .insert(dto::OPENAI_CAPABILITIES.into(), value.clone());
                Some(crypto::credential_tag(
                    keys,
                    &platform,
                    &kind,
                    &private.credentials,
                )?)
            } else {
                None
            };
            if let Some(value) = &self.mode {
                if value.is_string() && !dto::supports_openai_text(&private.credentials) {
                    return Err(invalid(
                        "a forced Responses route requires the chat_completions endpoint capability",
                    ));
                }
                private
                    .extra
                    .get_or_insert_with(Map::new)
                    .insert(MODE.into(), value.clone());
            }
            let sealed = crypto::seal(keys, &id, &private)?;
            sqlx::query("UPDATE upstream_account_data SET envelope=?,credential_tag=coalesce(?,credential_tag) WHERE account_id=?").bind(sealed).bind(tag).bind(id).execute(&mut *db).await?;
        }
        if inherited != 0
            && inherited == ids.len()
            && !other_fields
            && self.mode.is_none()
            && self.capabilities.is_none()
        {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "OPENAI_LONG_CONTEXT_PARENT_REQUIRED",
                "long-context billing is owned by parent accounts; select at least one parent account",
            ));
        }
        Ok(inherited)
    }
}

pub(super) async fn propagate(
    db: &mut SqliteConnection,
    keys: &Keys,
    parent: &str,
    enabled: bool,
) -> Result<()> {
    let shadows: Vec<(String, Vec<u8>)> = sqlx::query_as(
        "SELECT a.id,d.envelope FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.parent_account_id=? AND a.platform='openai' AND a.quota_dimension='spark'",
    ).bind(parent).fetch_all(&mut *db).await?;
    for (id, envelope) in shadows {
        let mut fields = crypto::open(keys, &id, &envelope)?;
        let extra = fields.extra.get_or_insert_with(Map::new);
        if extra.get(LONG_CONTEXT).and_then(Value::as_bool) == Some(enabled) {
            continue;
        }
        extra.insert(LONG_CONTEXT.into(), enabled.into());
        let sealed = crypto::seal(keys, &id, &fields)?;
        sqlx::query("UPDATE upstream_account_data SET envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?").bind(sealed).bind(&id).execute(&mut *db).await?;
        super::record_change(db, &id).await?;
    }
    Ok(())
}

#[test]
fn tier_endpoint_must_be_custom_http() {
    for (url, expected) in [
        ("https://API.OPENAI.COM.:443/v1", false),
        ("", false),
        ("file:///a", false),
        ("https://relay.example/v1", true),
    ] {
        assert_eq!(
            custom_endpoint(json!({"base_url":url}).as_object().unwrap()),
            expected
        );
    }
}
