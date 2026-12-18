use crate::Store;
use sqlx::SqliteConnection;

const MODEL: &str = "grok_default_text_model";
const MAPPING: &str = "grok_cross_client_model_map_enabled";
const MODE: &str = "grok_default_base_url_mode";

impl Store {
    pub const GROK_GATEWAY_KEYS: [&'static str; 3] = [MODEL, MAPPING, MODE];
}

fn text_model(raw: &str) -> &str {
    match raw.trim() {
        "" => "grok-4.5",
        model => model,
    }
}

fn base_mode(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "api" => "api",
        "us-east-1" => "us-east-1",
        "us-west-2" => "us-west-2",
        "eu-west-1" => "eu-west-1",
        _ => "cli",
    }
}

pub(crate) async fn default_text(db: &mut SqliteConnection) -> Result<String, sqlx::Error> {
    Ok(text_model(&archived(db, MODEL).await?).to_owned())
}

pub(crate) async fn default_endpoint(
    db: &mut SqliteConnection,
) -> Result<&'static str, sqlx::Error> {
    Ok(match base_mode(&archived(db, MODE).await?) {
        "api" => "https://api.x.ai/v1",
        "us-east-1" => "https://us-east-1.api.x.ai/v1",
        "us-west-2" => "https://us-west-2.api.x.ai/v1",
        "eu-west-1" => "https://eu-west-1.api.x.ai/v1",
        _ => "https://cli-chat-proxy.grok.com/v1",
    })
}

async fn archived(db: &mut SqliteConnection, name: &str) -> sqlx::Result<String> {
    Ok(
        sqlx::query_scalar("SELECT value FROM grok_gateway_settings WHERE name=?")
            .bind(name)
            .fetch_optional(db)
            .await?
            .unwrap_or_default(),
    )
}
