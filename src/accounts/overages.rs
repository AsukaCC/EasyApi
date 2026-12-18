//! Account editor semantics for Antigravity's opt-in provider credits.
use super::{Error, Result, dto::Object};
use serde_json::Value;

pub(super) const ENABLED: &str = "allow_overages";
pub(super) const SCOPE: &str = "AICredits";

pub(super) fn edit(saved: &mut Object, input: &mut Object) -> Result<()> {
    let previously_enabled = saved.get(ENABLED).and_then(Value::as_bool) == Some(true);
    let flag = input.remove(ENABLED);
    let enabled = flag
        .as_ref()
        .map(|v| {
            v.as_bool()
                .ok_or(Error::Bad("allow_overages must be a boolean"))
        })
        .transpose()?;
    if let Some(enabled) = enabled {
        saved.insert(ENABLED.into(), enabled.into());
    } else {
        saved.remove(ENABLED);
    }
    // This is the redacted read projection. Never overwrite a newer provider observation with it.
    input.remove("model_rate_limits");
    if previously_enabled == enabled.unwrap_or(false) {
        return Ok(());
    }
    if let Some(limits) = saved
        .get_mut("model_rate_limits")
        .and_then(Value::as_object_mut)
    {
        if previously_enabled {
            limits.remove(SCOPE);
        } else {
            limits.retain(|_, v| {
                v.get("reason")
                    .is_some_and(|reason| reason.as_str().is_some_and(|s| !s.is_empty()))
            });
        }
        if limits.is_empty() {
            saved.remove("model_rate_limits");
        }
    }
    Ok(())
}
