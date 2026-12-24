//! Persistent model support for the 404/503 distinction after a routing refusal.
use super::{
    crypto,
    dispatch::{mapped, retired},
    dto::PrivateFields,
    models,
};
use crate::auth::keys::Keys;
use futures_util::TryStreamExt;
use sqlx::SqliteConnection;

pub(super) fn supports(
    private: &PrivateFields,
    platform: &str,
    kind: &str,
    model: &str,
    owner: Option<&str>,
) -> bool {
    let rules = models::model_map(private.credentials.get("model_mapping"));
    if owner.is_some_and(|alias| rules.get(alias).is_none_or(|s| s.trim().is_empty()))
        || retired(model)
    {
        return false;
    }
    if platform == "openai" {
        let forwarding = models::model_map(private.credentials.get("model_forwarding"));
        if let Some(target) = super::model_forwarding::resolve(&forwarding, model) {
            return !retired(target);
        }
        if models::passthrough(private) {
            return true;
        }
    }
    let target = if platform == "openai" {
        super::model_forwarding::lookup(&rules, model)
    } else {
        mapped(&rules, model)
    };
    if let Some(target) = target {
        return !retired(target) && (kind != "bedrock" || !target.trim().is_empty());
    }
    if platform == "anthropic" && kind == "bedrock" {
        return true;
    }
    rules.is_empty()
        && (platform != "deepseek" || super::model_names::deepseek_servable(model))
        && (platform != "openai" || kind != "oauth" || super::model_names::oauth_servable(model))
}

/// A 404 requires a nonempty pool and evidence that every persistent candidate
/// rejects the model. An inconclusive diagnosis keeps the original 503.
pub(crate) async fn unsupported_model(
    db: &mut SqliteConnection,
    keys: &Keys,
    group: Option<&str>,
    platform: &str,
    model: &str,
    owner: Option<&str>,
) -> bool {
    let Some(group) = group else {
        return false;
    };
    unsupported_model_in_pool(
        db,
        keys,
        &super::scheduling_pool::Pool::group(Some(group)),
        platform,
        model,
        owner,
    )
    .await
}

pub(crate) async fn unsupported_model_in_pool(
    db: &mut SqliteConnection,
    keys: &Keys,
    pool: &super::scheduling_pool::Pool,
    platform: &str,
    model: &str,
    owner: Option<&str>,
) -> bool {
    diagnose(db, keys, pool, platform, model, owner)
        .await
        .unsupported
}

#[derive(Default)]
pub(crate) struct Diagnosis {
    pub unsupported: bool,
    wait_us: Option<i64>,
}

impl Diagnosis {
    pub fn retry_seconds(&self, cap: Option<i64>) -> Option<i64> {
        let wait = self.wait_us.filter(|v| *v > 0)?;
        Some((1 + (wait - 1) / 1_000_000).min(cap.filter(|v| *v > 0).unwrap_or(300)))
    }

    fn observe(&mut self, wait: i64) {
        self.wait_us = Some(self.wait_us.map_or(wait, |prior| prior.min(wait)));
    }
}

fn model_reset(private: &PrivateFields, platform: &str, kind: &str, model: &str) -> i64 {
    let extra = private.extra.as_ref();
    if extra.is_none_or(|values| !values.contains_key("model_rate_limits")) {
        return 0;
    }
    let rules = models::model_map(private.credentials.get("model_mapping"));
    let forwarding = models::model_map(private.credentials.get("model_forwarding"));
    let target = if platform == "openai" {
        super::model_forwarding::resolve(&forwarding, model)
            .or_else(|| super::model_forwarding::lookup(&rules, model))
    } else {
        mapped(&rules, model)
    }
    .unwrap_or(model);
    let target = super::model_names::outbound_model(platform, target);
    let codex = (platform == "openai" && kind == "oauth")
        .then(|| super::model_names::codex_forward_model(target));
    let family = match platform {
        "antigravity" => super::dispatch::gemini::quota_limits::shared_limit(target),
        "openai"
            if crate::image_request::native_model(target)
                || crate::image_request::native_model(model) =>
        {
            Some(super::openai_health::IMAGE_FAMILY)
        }
        _ => None,
    };
    [Some(model), Some(target), codex.as_deref(), family]
        .into_iter()
        .flatten()
        .filter_map(|name| super::temp_rules::model_reset_us(extra, name))
        .max()
        .unwrap_or(0)
}

// Only advertise a delay when every supporting account has a known cooldown.
// Unknown or corrupt state keeps the generic 503 without a misleading hint.
pub(crate) async fn diagnose(
    db: &mut SqliteConnection,
    keys: &Keys,
    pool: &super::scheduling_pool::Pool,
    platform: &str,
    model: &str,
    owner: Option<&str>,
) -> Diagnosis {
    let model = model.trim();
    if model.is_empty() || platform.is_empty() {
        return Diagnosis::default();
    }
    let mut rows = sqlx::query_as::<_, (String,String,Vec<u8>,i64)>(concat!(
        "SELECT a.id,a.account_type,d.envelope,max(coalesce(d.rate_limit_reset_at,0),coalesce(d.overload_until,0),coalesce(d.temp_unschedulable_until,0)) FROM managed_upstream_accounts a
         JOIN upstream_account_data d ON d.account_id=a.id
         WHERE a.platform=?1 AND a.deleted_at IS NULL AND d.status='active' AND d.schedulable=1 AND d.fingerprint_cooldown_until_us IS NULL AND ",
        super::scheduling_pool::includes!("a.id","?2","?3")
    )).bind(platform).bind(pool.group_ids_json.as_deref()).bind(pool.platform_wide).fetch(db);
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let mut found = false;
    let mut result = Diagnosis::default();
    loop {
        match rows.try_next().await {
            Ok(Some((id, kind, envelope, until))) => {
                let Ok(private) = crypto::open(keys, &id, &envelope) else {
                    return Diagnosis::default();
                };
                found = true;
                if supports(&private, platform, &kind, model, owner) {
                    let reset = until.saturating_mul(1_000_000).max(model_reset(
                        &private,
                        platform,
                        kind.as_str(),
                        model,
                    ));
                    if reset <= now {
                        return Diagnosis::default();
                    }
                    result.observe(reset.saturating_sub(now));
                }
            }
            Ok(None) => {
                result.unsupported = found && result.wait_us.is_none();
                return result;
            }
            Err(_) => return Diagnosis::default(),
        }
    }
}

#[test]
fn retry_after_waits_for_all_limits_on_the_first_recovering_route() {
    let private: PrivateFields = serde_json::from_value(serde_json::json!({"credentials":{"model_forwarding":{"alias":"gpt-6.3-astra"}},"extra":{"model_rate_limits":{
        "alias":{"rate_limit_reset_at":"1970-01-01T00:00:01Z"},
        "gpt-6.3-astra":{"rate_limit_reset_at":"1970-01-01T00:00:02.000001Z"}}}})).unwrap();
    let mut d = Diagnosis::default();
    assert_eq!(d.retry_seconds(None), None);
    d.observe(700_000_000);
    assert_eq!(d.retry_seconds(Some(0)), Some(300));
    d.observe(model_reset(&private, "openai", "apikey", "alias"));
    assert_eq!(d.retry_seconds(None), Some(3));
    assert_eq!(d.retry_seconds(Some(2)), Some(2));
    d.observe(0);
    assert_eq!(d.retry_seconds(None), None);
}

/// Ignore transient cooldowns when diagnosing whether the requested size exists.
pub(crate) async fn unsupported_image_tier(
    db: &mut SqliteConnection,
    keys: &Keys,
    pool: &super::scheduling_pool::Pool,
    model: &str,
    size: &str,
    owner: Option<&str>,
) -> Option<&'static str> {
    use crate::image_request::output::Tier;
    let tier = match Tier::classify(size)? {
        Tier::One => "1K",
        Tier::Two => "2K",
        Tier::Four => "4K",
    };
    let mut rows = sqlx::query_as::<_, (String, String, Vec<u8>)>(concat!(
        "SELECT a.id,a.account_type,d.envelope FROM managed_upstream_accounts a
         JOIN upstream_account_data d ON d.account_id=a.id WHERE a.platform='openai'
         AND a.account_type IN ('apikey','oauth') AND a.deleted_at IS NULL
         AND d.status='active' AND d.schedulable=1 AND d.fingerprint_cooldown_until_us IS NULL AND ",
        super::scheduling_pool::includes!("a.id", "?1", "?2")
    ))
    .bind(pool.group_ids_json.as_deref())
    .bind(pool.platform_wide)
    .fetch(db);
    let mut found = false;
    while let Some((id, kind, data)) = rows.try_next().await.ok()? {
        let private = crypto::open(keys, &id, &data).ok()?;
        if !supports(&private, "openai", &kind, model, owner) {
            continue;
        }
        if kind == "apikey" {
            return None;
        }
        found = true;
        let value = private
            .extra
            .as_ref()
            .and_then(|e| e.get(super::openai_image_sizes::KEY));
        if super::openai_image_sizes::rank(value, size).is_some() {
            return None;
        }
    }
    found.then_some(tier)
}
