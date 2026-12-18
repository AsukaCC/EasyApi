use crate::accounts::{Error, Result, bulk_openai, dto::Object};
use serde_json::Number;
pub(super) fn merge_extras(credentials: &mut Object, extras: Option<&Object>) {
    for (key, value) in extras.into_iter().flatten() {
        let key = key.trim();
        if !key.is_empty()
            && !matches!(
                key.to_ascii_lowercase().as_str(),
                "access_token"
                    | "refresh_token"
                    | "id_token"
                    | "expires_at"
                    | "email"
                    | "chatgpt_account_id"
                    | "chatgpt_user_id"
                    | "organization_id"
                    | "plan_type"
                    | "client_id"
                    | "auth_mode"
                    | "openai_auth_mode"
                    | "token_type"
                    | "chatgpt_account_is_fedramp"
                    | "agent_runtime_id"
                    | "agent_private_key"
                    | "task_id"
            )
        {
            credentials.insert(key.to_owned(), value.clone());
        }
    }
}

pub(super) fn validate(
    extra: Option<&Object>,
    concurrency: Option<i32>,
    priority: Option<i32>,
    rate_multiplier: Option<&Number>,
    load_factor: Option<i32>,
) -> Result<()> {
    if let Some(flag) = extra.and_then(|extra| extra.get(bulk_openai::LONG_CONTEXT)) {
        bulk_openai::billing_flag(flag)?;
    }
    if concurrency.is_some_and(|v| v < 0) {
        return Err(Error::Bad("concurrency must be >= 0"));
    }
    if priority.is_some_and(|v| v < 0) {
        return Err(Error::Bad("priority must be >= 0"));
    }
    if let Some(rate) = rate_multiplier {
        if rate.as_str().starts_with('-') && crate::groups::account_rate(rate) != Some(0) {
            return Err(Error::Bad("rate_multiplier must be >= 0"));
        }
        crate::groups::account_rate(rate)
            .ok_or(Error::Bad("invalid rate_multiplier precision or range"))?;
    }
    if load_factor.is_some_and(|v| v > 10000) {
        return Err(Error::Bad("load_factor must be <= 10000"));
    }
    Ok(())
}
