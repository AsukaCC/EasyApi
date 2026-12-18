use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value, json};
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Models {
    models: Option<BTreeMap<String, Model>>,
    deprecated_model_ids: Option<BTreeMap<String, Replacement>>,
}
#[derive(Deserialize)]
struct Replacement {
    #[serde(default, rename = "newModelId")]
    new_id: String,
}
#[derive(Deserialize)]
struct Model {
    #[serde(rename = "quotaInfo")]
    quota: Option<Quota>,
    #[serde(flatten)]
    detail: Detail,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all(deserialize = "camelCase", serialize = "snake_case"))]
struct Detail {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    supports_images: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    supports_thinking: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking_budget: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recommended: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    supported_mime_types: BTreeMap<String, bool>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Quota {
    remaining_fraction: f64,
    reset_time: String,
}
impl Quota {
    fn used(&self) -> f64 {
        (1. - self.remaining_fraction) * 100.
    }
    fn reset(&self) -> Option<DateTime<FixedOffset>> {
        DateTime::parse_from_rfc3339(&self.reset_time).ok()
    }
}
pub(super) fn empty(now: DateTime<Utc>) -> Value {
    json!({"updated_at":now,"five_hour":null})
}
impl Models {
    pub(super) fn view(self, now: DateTime<Utc>) -> Value {
        let mut info = empty(now);
        let models = self.models.unwrap_or_default();
        if let Some(q) = [
            "claude-sonnet-4-20250514",
            "claude-sonnet-4",
            "gemini-2.5-pro",
        ]
        .iter()
        .find_map(|id| models.get(*id)?.quota.as_ref())
        {
            let reset = q.reset();
            info["five_hour"] = json!({"utilization":q.used(),"resets_at":reset,"remaining_seconds":reset.map_or(0,|t|t.signed_duration_since(now).num_seconds().max(0))});
        }
        for (name, m) in models {
            if let Some(q) = m.quota {
                info["antigravity_quota"][&name] =
                    json!({"utilization":q.used(),"reset_time":q.reset_time});
                info["antigravity_quota_details"][&name] = json!(m.detail);
            }
        }
        for (old, to) in self.deprecated_model_ids.unwrap_or_default() {
            info["model_forwarding_rules"][old] = to.new_id.into();
        }
        info
    }
}
pub(super) fn attach_tier(info: &mut Value, reply: &Value) {
    if let Some(tier) = ["paidTier", "currentTier"].into_iter().find_map(|k| {
        reply[k]
            .as_str()
            .or_else(|| reply[k]["id"].as_str())
            .filter(|s| !s.is_empty())
    }) {
        let lower = tier.to_ascii_lowercase();
        info["subscription_tier_raw"] = tier.into();
        info["subscription_tier"] = ["ultra", "pro", "free"]
            .into_iter()
            .find(|s| lower.contains(s))
            .unwrap_or("unknown")
            .to_ascii_uppercase()
            .into();
    }
    if let Some(items) = reply["paidTier"]["availableCredits"]
        .as_array()
        .filter(|items| !items.is_empty())
    {
        info["ai_credits"] = Value::Array(
            items
                .iter()
                .map(|c| {
                    let mut fields = Map::new();
                    if let Some(kind) = c["creditType"].as_str().filter(|k| !k.is_empty()) {
                        fields.insert("credit_type".into(), kind.into());
                    }
                    for (from, to) in [
                        ("creditAmount", "amount"),
                        ("minimumCreditAmountForUsage", "minimum_balance"),
                    ] {
                        if let Some(value) = c[from]
                            .as_str()
                            .and_then(|s| s.trim().parse::<Number>().ok())
                            .filter(|n| n.as_f64() != Some(0.))
                        {
                            fields.insert(to.into(), value.into());
                        }
                    }
                    Value::Object(fields)
                })
                .collect(),
        );
    }
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Groups {
    groups: Option<Vec<Group>>,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Group {
    display_name: String,
    description: String,
    buckets: Option<Vec<Bucket>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bucket {
    #[serde(default)]
    bucket_id: String,
    #[serde(default)]
    window: String,
    #[serde(default)]
    remaining_fraction: f64,
    #[serde(default)]
    reset_time: String,
}
impl Groups {
    pub(super) fn attach(self, info: &mut Value) {
        let mut groups = Vec::new();
        for group in self.groups.unwrap_or_default() {
            let Some(mut buckets) = group.buckets.filter(|b| !b.is_empty()) else {
                continue;
            };
            let key = buckets
                .iter()
                .find_map(|b| {
                    b.bucket_id
                        .rsplit_once('-')
                        .map(|(k, _)| k)
                        .filter(|k| !k.is_empty())
                })
                .unwrap_or("")
                .to_owned();
            buckets.sort_by_key(|b| match b.window.as_str() {
                "5h" => 0,
                "weekly" => 1,
                _ => 2,
            });
            let windows = buckets.into_iter().map(|bucket| {
                let quota = Quota { remaining_fraction: bucket.remaining_fraction, reset_time: bucket.reset_time };
                json!({"window":bucket.window,"utilization":quota.used().max(0.),"resets_at":quota.reset()})
            }).collect::<Vec<_>>();
            let mut item = json!({"key":key,"name":group.display_name,"windows":windows});
            if !group.description.is_empty() {
                item["description"] = group.description.into();
            }
            groups.push(item);
        }
        if !groups.is_empty() {
            info["antigravity_quota_groups"] = Value::Array(groups);
        }
    }
}
