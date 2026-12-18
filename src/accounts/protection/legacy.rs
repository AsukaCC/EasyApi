//! Protection-specific comparison for rollback data omitted by older ZIPs.
use super::Value;
use crate::accounts::source_snapshot::equivalent;

pub(in crate::accounts) const FIELDS: &[&str] = &[
    "anti_degrade",
    "anti_degradation",
    "protection_scope",
    super::INTEGRITY_MODE,
];
// Older account exports can omit the rollback object. All supplied marker fields
// and an explicitly supplied rollback object still have to match the source.
pub(in crate::accounts) fn matches_source(field: &str, source: &Value, supplied: &Value) -> bool {
    if field == "anti_degrade"
        && let (Some(original), Some(backup)) = (source.as_object(), supplied.as_object())
        && original.contains_key("prev")
        && !backup.contains_key("prev")
    {
        return original.len() == backup.len() + 1
            && backup.iter().all(|(key, value)| {
                original
                    .get(key)
                    .is_some_and(|source| equivalent(source, value))
            });
    }
    equivalent(source, supplied)
}
