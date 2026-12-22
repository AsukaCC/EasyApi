use crate::{
    Store,
    auth::{Admin, Error},
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;

pub(super) mod location;

#[derive(Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rule {
    pub enabled: bool,
    field: String,
    action: String,
    value: String,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    pub revision: u64,
    identity: String,
    user_agent: String,
    originator: String,
    version: String,
    location_enabled: bool,
    country: String,
    region: String,
    city: String,
    timezone: String,
    country_mode: String,
    custom_country: String,
    residency: String,
    routing_override: String,
    pub max_age_ms: u64,
    pub idle_timeout_ms: u64,
    pub stream_idle_ms: u64,
    pub dial_timeout_ms: u64,
    pub guardian_review: bool,
    pub reset_lead_minutes: u32,
    pub reset_weekly: bool,
    pub weekly_remaining: u8,
    pub weekly_min_reset_days: u8,
    pub warmup_enabled: bool,
    pub warmup_cron: String,
    pub warmup_model: String,
    min_desktop: String,
    min_cli: String,
    privacy_enabled: bool,
    rules: Vec<Rule>,
}

fn version(value: &str) -> Option<[u32; 3]> {
    let mut parts = value.split('.');
    let numbers = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(numbers)
}

fn country(code: &str) -> bool {
    code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase())
}

impl Settings {
    fn defaults() -> Self {
        Self {
            identity: "inherit".into(),
            country_mode: "passthrough".into(),
            max_age_ms: 3600000,
            weekly_remaining: 5,
            warmup_cron: "0 8 * * *".into(),
            warmup_model: "gpt-5.4-mini".into(),
            ..Self::default()
        }
    }

    fn validate(&self) -> Result<(), &'static str> {
        if !matches!(self.identity.as_str(), "inherit" | "custom" | "passthrough")
            || self.identity == "custom" && self.user_agent.trim().is_empty()
            || [
                &self.user_agent,
                &self.originator,
                &self.version,
                &self.residency,
                &self.routing_override,
            ]
            .iter()
            .any(|s| s.len() > 256 || !s.is_ascii() || s.chars().any(char::is_control))
        {
            return Err("Invalid OpenAI request identity or routing headers");
        }
        if !matches!(
            self.country_mode.as_str(),
            "passthrough" | "default" | "follow_location" | "custom"
        ) || self.country_mode == "custom" && !country(&self.custom_country)
            || self.location_enabled
                && (!country(&self.country)
                    || !self.timezone.is_empty() && self.timezone.parse::<chrono_tz::Tz>().is_err())
            || [&self.city, &self.region, &self.timezone]
                .iter()
                .any(|s| s.len() > 128)
        {
            return Err("Invalid country or time zone");
        }
        if self.max_age_ms == 0
            || [
                self.max_age_ms,
                self.idle_timeout_ms,
                self.stream_idle_ms,
                self.dial_timeout_ms,
            ]
            .into_iter()
            .any(|ms| ms > 86400000)
        {
            return Err("Invalid WebSocket timeout");
        }
        if self.reset_lead_minutes > 10080
            || self.weekly_remaining > 100
            || self.weekly_min_reset_days > 7
        {
            return Err("Invalid reset credit threshold");
        }
        if self.warmup_enabled
            && (crate::cron::Schedule::parse(&self.warmup_cron, chrono_tz::UTC).is_none()
                || !crate::accounts::openai_ws::model_name(&self.warmup_model))
        {
            return Err("Invalid warmup schedule or model");
        }
        if [&self.min_cli, &self.min_desktop]
            .iter()
            .any(|s| !s.is_empty() && version(s).is_none())
        {
            return Err("Use major.minor.patch for client versions");
        }
        if self.rules.len() > 64
            || self.rules.iter().any(|rule| {
                !matches!(rule.action.as_str(), "remove" | "replace" | "block")
                    || !matches!(
                        rule.field.as_str(),
                        "metadata"
                            | "client_metadata"
                            | "user"
                            | "safety_identifier"
                            | "prompt_cache_key"
                            | "request_country"
                    )
                    || rule.action == "replace"
                        && matches!(rule.field.as_str(), "metadata" | "client_metadata")
                    || rule.value.len() > 256
            })
        {
            return Err("Invalid privacy rule");
        }
        Ok(())
    }

    pub fn client_allowed(&self, headers: &HeaderMap) -> bool {
        let ua = headers
            .get("user-agent")
            .and_then(|s| s.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        for (prefix, required) in [
            ("codex_app/", &self.min_desktop),
            ("codex_chatgpt_desktop/", &self.min_desktop),
            ("codex desktop/", &self.min_desktop),
            ("codex_cli_rs/", &self.min_cli),
            ("codex-cli/", &self.min_cli),
            ("codex-tui/", &self.min_cli),
        ] {
            if let Some((_, rest)) = ua.split_once(prefix)
                && let Some(minimum) = version(required)
            {
                let current = rest
                    .split(|c: char| !c.is_ascii_digit() && c != '.')
                    .next()
                    .unwrap_or_default();
                return version(current).is_some_and(|v| v >= minimum);
            }
        }
        true
    }

    pub fn apply_headers(&self, headers: &mut HeaderMap, inbound: Option<&HeaderMap>) {
        for (name, configured) in [
            ("user-agent", &self.user_agent),
            ("originator", &self.originator),
            ("version", &self.version),
        ] {
            let value = match self.identity.as_str() {
                "custom" if !configured.is_empty() => HeaderValue::from_str(configured).ok(),
                "passthrough" => inbound.and_then(|h| h.get(name)).cloned(),
                _ => None,
            };
            if let Some(value) = value {
                headers.insert(name, value);
            }
        }
        for (name, configured) in [
            ("x-openai-internal-codex-residency", &self.residency),
            ("x-openai-account-routing-override", &self.routing_override),
        ] {
            if !configured.is_empty()
                && let Ok(value) = HeaderValue::from_str(configured)
            {
                headers.insert(name, value);
            }
        }
    }

    pub fn modifies_body(&self) -> bool {
        self.location_enabled
            || !matches!(self.country_mode.as_str(), "" | "passthrough")
            || self.privacy_enabled && !self.rules.is_empty()
    }

    pub fn apply_body(&self, body: &mut Map<String, Value>) -> Result<(), &'static str> {
        match self.country_mode.as_str() {
            "default" => {
                body.insert("request_country".into(), Value::Null);
            }
            "custom" => {
                body.insert("request_country".into(), json!(self.custom_country));
            }
            "follow_location" if self.location_enabled => {
                body.insert("request_country".into(), json!(self.country));
            }
            _ => {}
        }
        if self.location_enabled
            && let Some(tools) = body.get_mut("tools").and_then(Value::as_array_mut)
        {
            for tool in tools {
                if matches!(
                    tool["type"].as_str(),
                    Some("web_search" | "web_search_preview")
                ) {
                    let mut location = json!({"type":"approximate","country":self.country});
                    for (key, value) in [
                        ("region", &self.region),
                        ("city", &self.city),
                        ("timezone", &self.timezone),
                    ] {
                        if !value.is_empty() {
                            location[key] = json!(value);
                        }
                    }
                    tool["user_location"] = location;
                }
            }
        }
        if self.privacy_enabled {
            for rule in self.rules.iter().filter(|r| r.enabled) {
                if let Some(field) = body.get_mut(&rule.field) {
                    match rule.action.as_str() {
                        "remove" => {
                            body.remove(&rule.field);
                        }
                        "replace" => *field = json!(rule.value),
                        _ => return Err("Request blocked by the OpenAI privacy policy"),
                    }
                }
            }
        }
        Ok(())
    }
}

pub(crate) async fn load(db: &mut SqliteConnection) -> Result<Settings, sqlx::Error> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT openai_upstream FROM panel_settings WHERE singleton=1")
            .fetch_one(db)
            .await?;
    raw.map(|s| serde_json::from_str(&s).map_err(|e| sqlx::Error::Decode(Box::new(e))))
        .unwrap_or_else(|| Ok(Settings::defaults()))
}

pub(super) async fn read(State(store): State<Store>, _: Admin) -> Result<Json<Value>, Error> {
    Ok(super::ok(load(&mut *store.0.acquire().await?).await?))
}

pub(super) async fn update(
    State(store): State<Store>,
    headers: HeaderMap,
    body: Result<Json<Settings>, JsonRejection>,
) -> Result<Response, Error> {
    let claims = store.admin_claims(&headers)?;
    let Ok(Json(mut settings)) = body else {
        return Ok(super::cooldown::bad("Invalid platform gateway settings"));
    };
    if let Err(message) = settings.validate() {
        return Ok(super::cooldown::bad(message));
    }
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &claims).await?;
    let current = load(&mut tx).await?;
    if current.revision != settings.revision {
        return Ok((
            StatusCode::CONFLICT,
            Json(json!({"code":409,"message":"Gateway settings changed. Reload before saving."})),
        )
            .into_response());
    }
    settings.revision += 1;
    sqlx::query("UPDATE panel_settings SET openai_upstream=? WHERE singleton=1")
        .bind(json!(settings).to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(super::ok(settings).into_response())
}
