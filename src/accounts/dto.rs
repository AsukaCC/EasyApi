use crate::proxies::null_default;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

pub(super) type Object = Map<String, Value>;

pub(super) const REQUEST_ID_HEADER: &str = "upstream_request_id_header";
pub(super) const OPENAI_CAPABILITIES: &str = "openai_capabilities";

pub(super) fn capability_config(value: &Value) -> bool {
    match value {
        Value::Array(values) => values.iter().all(Value::is_string),
        Value::Object(map) => map.values().all(Value::is_boolean),
        Value::Null => true,
        _ => false,
    }
}

pub(super) fn supports_openai_text(credentials: &Object) -> bool {
    supports_endpoint(credentials, "chat_completions")
}

pub(super) fn supports_endpoint(credentials: &Object, endpoint: &str) -> bool {
    let matches = |s: &str| {
        s.trim().eq_ignore_ascii_case(endpoint)
            || endpoint == "alpha_search" && s.trim().eq_ignore_ascii_case("chat_completions")
    };
    match credentials.get(OPENAI_CAPABILITIES) {
        None | Some(Value::Null) => true,
        Some(Value::Array(names)) => names.iter().filter_map(Value::as_str).any(matches),
        Some(Value::Object(flags)) => flags
            .iter()
            .any(|(k, v)| matches(k) && v.as_bool() == Some(true)),
        _ => false,
    }
}
pub(super) const PUBLIC_CREDENTIAL_FIELDS: &[&str] = &[
    "email",
    "plan_type",
    "subscription_tier",
    "base_url",
    "subscription_expires_at",
];

pub(super) fn bulk_policy_field(name: &str, value: &Value) -> Option<bool> {
    Some(match name {
        "intercept_warmup_requests" | "custom_error_codes_enabled" => value.is_boolean(),
        "custom_error_codes" => value.as_array().is_some_and(|codes| {
            codes
                .iter()
                .all(|v| v.as_i64().is_some_and(|n| (100..=599).contains(&n)))
        }),
        _ => return None,
    })
}

pub(super) fn editor_policy_field(kind: &str, name: &str, value: &Value) -> Option<bool> {
    bulk_policy_field(name, value)
        .or_else(|| super::temp_rules::editor_field(name, value))
        .or_else(|| {
            if kind == "apikey" {
                super::dispatch::pool::editor_field(name, value)
            } else {
                None
            }
        })
}

pub(super) fn editor_model_fields(platform: &str, kind: &str) -> &'static [&'static str] {
    match (platform, kind) {
        ("openai", "oauth" | "apikey") => &super::shadow::MODEL_FIELDS,
        ("anthropic", "bedrock")
        | ("gemini" | "anthropic", "service_account")
        | (_, "apikey")
        | ("gemini" | "antigravity" | "grok", "oauth") => &["model_mapping"],
        _ => &[],
    }
}

pub(super) fn model_map(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|m| m.values().all(Value::is_string))
}

pub(super) fn upstream_request_id(
    headers: &axum::http::HeaderMap,
    name: Option<&axum::http::HeaderName>,
    echoes_secret: impl Fn(&str) -> bool,
) -> Option<String> {
    let name = name?;
    if matches!(
        name.as_str(),
        "set-cookie" | "cookie" | "authorization" | "proxy-authorization" | "x-api-key"
    ) {
        return None;
    }
    let value = std::str::from_utf8(headers.get(name)?.as_bytes())
        .ok()?
        .trim();
    if value.is_empty() || echoes_secret(value) {
        return None;
    }
    Some(value[..value.floor_char_boundary(128)].to_owned())
}

pub(super) fn request_id_header(value: &Value) -> std::result::Result<Option<&str>, &'static str> {
    if value.is_null() {
        return Ok(None);
    }
    let name = value
        .as_str()
        .ok_or("upstream_request_id_header must be a string")?
        .trim();
    if name.is_empty() {
        return Ok(None);
    }
    if name.len() > 64 || axum::http::HeaderName::from_bytes(name.as_bytes()).is_err() {
        return Err(
            "upstream_request_id_header must be a valid HTTP header name of at most 64 bytes",
        );
    }
    Ok(Some(name))
}

#[derive(Serialize, Deserialize)]
pub(super) struct PrivateFields {
    pub credentials: Object,
    pub extra: Option<Object>,
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error_message: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub temp_unschedulable_reason: String,
}

#[derive(Deserialize)]
pub(super) struct Row {
    #[serde(default, deserialize_with = "null_default")]
    pub name: String,
    #[serde(default, deserialize_with = "null_default")]
    pub platform: String,
    #[serde(rename = "type", default, deserialize_with = "null_default")]
    pub kind: String,
    #[serde(default, deserialize_with = "null_default")]
    pub credentials: Object,
    pub extra: Option<Object>,
    pub notes: Option<String>,
    pub proxy_key: Option<String>,
    #[serde(default, deserialize_with = "null_default")]
    pub priority: i64,
    #[serde(default, deserialize_with = "null_default")]
    pub concurrency: i64,
    pub expires_at: Option<i64>,
    pub subscription_deadline_at: Option<i64>,
    pub rate_multiplier: Option<Number>,
    pub auto_pause_on_expired: Option<bool>,
}

// The pinned Ent Account.name validator limits UTF-8 bytes. PostgreSQL text
// also rejects embedded NUL before an ordinary account write can commit.
pub(super) fn valid_new_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 100 && !name.contains('\0')
}

// Bulk edits in the pinned repository write varchar(100) directly.
pub(super) fn fits_name_column(name: &str) -> bool {
    name.chars().count() <= 100 && !name.contains('\0')
}

impl Row {
    pub fn prepare(&mut self, bound_migration: bool) -> std::result::Result<i64, &'static str> {
        if self.name.trim().is_empty() {
            return Err("account name is required");
        }
        // A source-bound restore can contain a historical name written directly
        // to PostgreSQL varchar(100), whose limit is measured in characters.
        let name_valid = if bound_migration {
            fits_name_column(&self.name)
        } else {
            valid_new_name(&self.name)
        };
        if !name_valid {
            return Err("invalid account name");
        }
        if self.platform.trim().is_empty() {
            return Err("account platform is required");
        }
        if self.platform.len() > 50 {
            return Err("invalid account platform");
        }
        if self.kind.trim().is_empty() {
            return Err("account type is required");
        }
        if self.credentials.is_empty() {
            return Err("account credentials is required");
        }
        let supported = match self.kind.as_str() {
            "apikey" | "oauth" | "setup-token" | "upstream" => true,
            "bedrock" | "service_account" => bound_migration,
            _ => false,
        };
        if !supported || self.platform == "typesafe" && self.kind != "apikey" {
            return Err("invalid account type");
        }
        let rate = self.rate_multiplier.as_ref().map_or(Ok(10000), |n| {
            crate::groups::account_rate(n).ok_or_else(|| {
                if n.as_str().starts_with('-') {
                    "rate_multiplier must be >= 0"
                } else {
                    "invalid rate_multiplier precision or range"
                }
            })
        })?;
        if i32::try_from(self.concurrency).is_err() || i32::try_from(self.priority).is_err() {
            return Err("concurrency or priority is outside the signed 32-bit range");
        }
        // The ordinary UI creates an account. A bound migration restores a row
        // that may already have signed scheduling values from a bulk edit.
        if !bound_migration {
            if self.concurrency < 0 {
                return Err("concurrency must be >= 0");
            }
            if self.priority < 0 {
                return Err("priority must be >= 0");
            }
            if self.platform == "grok" && self.kind == "oauth" && self.concurrency == 0 {
                self.concurrency = 1;
            }
        }
        let api_key = self.platform == "openai" && self.kind == "apikey";
        if api_key {
            super::retired_fields::api_credentials(&mut self.credentials);
            self.auto_pause_on_expired = Some(false);
            if let Some(extra) = &mut self.extra {
                super::retired_fields::api_extra(extra);
            }
        }
        sanitize_credentials(&mut self.credentials);
        if self.credentials.is_empty() {
            return Err("account credentials required after sanitization");
        }
        if !bound_migration && !api_key {
            super::bulk_openai::prepare_billing_flag(&self.platform, &mut self.extra)
                .map_err(|_| "invalid long context billing flag")?;
        }
        if let Some(extra) = self.extra.as_mut() {
            super::retired_fields::discard(extra);
            super::grok_media::normalize(&self.platform, extra)?;
            if let Some(value) = extra.get(REQUEST_ID_HEADER).filter(|v| !v.is_null()) {
                if let Some(name) = request_id_header(value)? {
                    extra.insert(REQUEST_ID_HEADER.into(), name.to_owned().into());
                } else {
                    extra.remove(REQUEST_ID_HEADER);
                }
            }
            clear_imported_probe_state(extra);
            if bound_migration
                && self.platform == "openai"
                && extra
                    .get(super::bulk_openai::LONG_CONTEXT)
                    .is_some_and(|v| !v.is_boolean())
            {
                return Err("invalid long context billing flag");
            }
        }
        if !bound_migration {
            self.notes = self
                .notes
                .take()
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty());
            self.expires_at = self.expires_at.map(|x| x.max(0));
        }
        Ok(rate)
    }
}

pub(super) fn sanitize_credentials(credentials: &mut Object) {
    for key in [
        "password",
        "sso_token",
        "sso",
        "sso-rw",
        "clearTextPassword",
        "cookie",
    ] {
        credentials.remove(key);
    }
}

pub(super) fn clear_imported_probe_state(extra: &mut Object) {
    for key in super::billing_probe::MANAGED_FIELDS
        .into_iter()
        .chain(super::ollama::MANAGED_FIELDS.iter().copied())
    {
        extra.remove(key);
    }
}

impl PrivateFields {
    pub fn credential_status(&self) -> Object {
        let mut status = Object::new();
        for key in [
            "login_username",
            "login_password",
            "login_totp_secret",
            "access_token",
            "refresh_token",
            "id_token",
            "agent_private_key",
            "api_key",
            "session_key",
            "aws_secret_access_key",
            "aws_session_token",
            "service_account_json",
            "service_account",
            "private_key",
        ] {
            if self.credentials.get(key).is_some_and(|v| {
                !v.is_null() && v.as_bool() != Some(false) && v.as_str() != Some("")
            }) {
                status.insert(format!("has_{key}"), true.into());
            }
        }
        status
    }
    pub fn public_fields(input: Option<&Object>, names: &[&str]) -> Object {
        names
            .iter()
            .filter_map(|&k| {
                input?
                    .get(k)
                    .filter(|v| v.is_string() || v.is_boolean() || v.is_number())
                    .map(|v| (k.to_owned(), v.clone()))
            })
            .collect()
    }
}
