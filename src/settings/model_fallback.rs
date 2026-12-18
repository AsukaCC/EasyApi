use super::Changes;
use crate::Store;
use serde::Serialize;
use sqlx::{FromRow, SqliteConnection};

const ENABLED: &str = "enable_model_fallback";
const ANTHROPIC: &str = "fallback_model_anthropic";
const OPENAI: &str = "fallback_model_openai";
const DEFAULT_ANTHROPIC: &str = "claude-3-5-sonnet-20241022";
const DEFAULT_OPENAI: &str = "gpt-4o";

impl Store {
    pub const MODEL_FALLBACK_KEYS: [&'static str; 3] = [ENABLED, ANTHROPIC, OPENAI];
}

#[derive(Serialize, FromRow)]
pub(super) struct Settings {
    enable_model_fallback: bool,
    fallback_model_anthropic: String,
    fallback_model_openai: String,
}

pub(super) async fn read(db: &mut SqliteConnection) -> Result<Settings, sqlx::Error> {
    sqlx::query_as("SELECT EXISTS(SELECT 1 FROM model_fallback_settings WHERE name=? AND value='true') AS enable_model_fallback,
        coalesce((SELECT value FROM model_fallback_settings WHERE name=? AND value<>''),?) AS fallback_model_anthropic,
        coalesce((SELECT value FROM model_fallback_settings WHERE name=? AND value<>''),?) AS fallback_model_openai")
        .bind(ENABLED).bind(ANTHROPIC).bind(DEFAULT_ANTHROPIC).bind(OPENAI).bind(DEFAULT_OPENAI).fetch_one(db).await
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Settings,
    changes: &Changes,
) -> Result<Vec<&'static str>, sqlx::Error> {
    let mut fields = Vec::new();
    let flag = changes.enable_model_fallback.map(|v| v.to_string());
    let old_flag = before.enable_model_fallback.to_string();
    for (key, submitted, old, default) in [
        (ENABLED, flag.as_deref(), old_flag.as_str(), "false"),
        (
            ANTHROPIC,
            changes.fallback_model_anthropic.as_deref(),
            before.fallback_model_anthropic.as_str(),
            DEFAULT_ANTHROPIC,
        ),
        (
            OPENAI,
            changes.fallback_model_openai.as_deref(),
            before.fallback_model_openai.as_str(),
            DEFAULT_OPENAI,
        ),
    ] {
        if let Some(value) = submitted {
            sqlx::query("INSERT INTO model_fallback_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
                .bind(key).bind(value).execute(&mut *db).await?;
            let effective = if value.is_empty() { default } else { value };
            if effective != old {
                fields.push(key);
            }
        }
    }
    Ok(fields)
}
