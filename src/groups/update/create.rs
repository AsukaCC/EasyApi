use super::{BAD, Fields, Mode, Stored, take, write};
use crate::groups::{Error, Result};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(in crate::groups) async fn apply(db: &mut SqliteConnection, mut req: Fields) -> Result<Value> {
    let name = take::<String>(&mut req, "name")?
        .filter(|s| !s.is_empty())
        .ok_or(Error::BadUpdate("Invalid request: name is required"))?;
    if name.len() > 100 {
        return Err(Error::UpdateService);
    }
    let platform = take::<String>(&mut req, "platform")?
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "openai".into());
    if platform != "openai" {
        return Err(Error::BadUpdate("Invalid group platform"));
    }
    for key in ["id", "status", "sort_order", "created_at", "updated_at"] {
        req.remove(key);
    }
    // The fixed CreateGroup accepts this boolean in the request but never assigns it to the new record.
    take::<bool>(&mut req, "model_routing_enabled")?;
    if platform == "openai"
        && req
            .get("codex_models_manifest_config")
            .and_then(|v| v.get("enabled"))
            == Some(&Value::Bool(true))
    {
        return Err(Error::Policy(
            "INVALID_CODEX_MODELS_MANIFEST_CONFIG",
            "codex models manifest config cannot be enabled at group creation; configure it after creation in the group editor",
        ));
    }
    if req.get("peak_rate_enabled") == Some(&Value::Bool(true))
        && req.get("subscription_type").and_then(Value::as_str) != Some("subscription")
    {
        return Err(Error::BadUpdate("Peak rate requires a subscription group"));
    }
    for k in [
        "rate_multiplier",
        "image_rate_multiplier",
        "video_rate_multiplier",
    ] {
        if let Some(n) = req.get(k).and_then(Value::as_number)
            && crate::groups::fixed::units(n.as_str(), 4).map_err(|_| BAD)? < 0
        {
            return Err(Error::UpdateService);
        }
    }
    let config = json!({"long_context_pricing_enabled":false});
    let operator = json!({"force_openai_fast":false,"force_openai_ultrafast":false,"free_openai_fast":false,
        "profit_control_enabled":false,"profit_min_margin":0,"profit_safety_buffer":0,"model_pricing":[],"model_routing":null,"model_routing_enabled":false,
        "default_mapped_model":"","messages_dispatch_model_config":{},"models_list_config":{"enabled":false},"codex_models_manifest_config":{"enabled":false}});
    let draft = Stored {
        name,
        description: String::new(),
        platform,
        status: "active".into(),
        subscription_type: "standard".into(),
        is_exclusive: false,
        rate_units: 0,
        config: config.to_string(),
        admin_config: Some(operator.to_string()),
    };
    write(
        db,
        &uuid::Uuid::now_v7().to_string(),
        req,
        draft,
        Mode::Create,
    )
    .await
}
