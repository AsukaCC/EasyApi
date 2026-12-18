use super::dto::PrivateFields;
use serde_json::{Map, Value};

const CACHE: &str = "grok_client_tool_cache_enabled";
const BILLING: &str = "grok_billing_snapshot";
const USAGE: &str = "grok_usage_snapshot";
const LEGACY_QUOTA: &str = "grok_quota_snapshot";

pub(super) fn apply(fields: &mut PrivateFields, kind: &str, incoming: &mut Map<String, Value>) {
    // These are server observations. An editor can be open while a newer probe commits.
    for key in [BILLING, USAGE, LEGACY_QUOTA, "grok_observed_models"] {
        incoming.remove(key);
    }
    for key in super::grok_quota::passive::SCHEDULER_FIELDS {
        incoming.remove(*key);
    }
    if kind == "oauth"
        && let Some(setting) = incoming.remove(CACHE)
    {
        fields
            .extra
            .get_or_insert_with(Map::new)
            .insert(CACHE.into(), setting);
    }
}
