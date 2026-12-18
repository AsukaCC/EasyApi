use super::profile::{Profile, ProfilePatch};
use super::{Fault, invalid, invalid_body};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

#[derive(Default, Deserialize, Serialize)]
struct Filter {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    models: Option<Vec<String>>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Policy {
    pub(super) enabled: bool,
    pub(super) mode: String,
    pub(super) sample_rate: i64,
    all_groups: bool,
    group_ids: Vec<String>,
    pub(super) record_non_hits: bool,
    pub(super) worker_count: i64,
    pub(super) queue_size: i64,
    pub(super) block_status: i64,
    pub(super) block_message: String,
    pub(super) email_on_hit: bool,
    pub(super) auto_ban_enabled: bool,
    pub(super) ban_threshold: i64,
    pub(super) violation_window_hours: i64,
    pub(super) hit_retention_days: i64,
    pub(super) non_hit_retention_days: i64,
    pub(super) pre_hash_check_enabled: bool,
    pub(super) blocked_keywords: Vec<String>,
    pub(super) keyword_blocking_mode: String,
    model_filter: Filter,
    pub(super) cyber_policy_exclude_from_ban_count: bool,
}
const BLOCK_MESSAGE: &str = "内容审计命中风险规则，请调整输入后重试";
impl Default for Policy {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: "pre_block".into(),
            sample_rate: 100,
            all_groups: true,
            group_ids: vec![],
            record_non_hits: false,
            worker_count: 4,
            queue_size: 32768,
            block_status: 403,
            block_message: BLOCK_MESSAGE.into(),
            email_on_hit: true,
            auto_ban_enabled: true,
            ban_threshold: 10,
            violation_window_hours: 720,
            hit_retention_days: 180,
            non_hit_retention_days: 3,
            pre_hash_check_enabled: false,
            blocked_keywords: vec![],
            keyword_blocking_mode: "keyword_and_api".into(),
            model_filter: Filter {
                kind: "all".into(),
                models: None,
            },
            cyber_policy_exclude_from_ban_count: false,
        }
    }
}
pub(super) fn bounded(value: i64, default: i64, max: i64) -> i64 {
    if value <= 0 { default } else { value.min(max) }
}
fn names(values: Vec<String>, limit: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .into_iter()
        .map(|s| s.trim().chars().take(200).collect::<String>())
        .filter(|s| !s.is_empty() && seen.insert(s.to_lowercase()))
        .take(limit)
        .collect()
}
impl Policy {
    fn update(&mut self, patch: &Value, require_models: bool) -> Result<(), Fault> {
        // Only patch known policy fields. Engine credentials belong to their respective profiles.
        let mut current = serde_json::to_value(&*self).map_err(|_| Fault::Storage)?;
        for (field, value) in current.as_object_mut().ok_or(Fault::Storage)? {
            if let Some(next) = patch.get(field).filter(|v| !v.is_null()) {
                *value = next.clone();
            }
        }
        *self = serde_json::from_value(current).map_err(|_| invalid_body())?;
        self.mode = match self.mode.trim() {
            "" => "pre_block",
            "pre_block" | "observe" | "off" => self.mode.trim(),
            _ => {
                return Err(invalid(
                    "INVALID_CONTENT_MODERATION_MODE",
                    "内容审计模式无效",
                ));
            }
        }
        .to_owned();
        self.sample_rate = self.sample_rate.clamp(0, 100);
        self.worker_count = bounded(self.worker_count, 4, 32);
        self.queue_size = bounded(self.queue_size, 32768, 100000);
        self.block_status = bounded(self.block_status, 403, i64::MAX);
        if !(400..=599).contains(&self.block_status) {
            return Err(invalid(
                "INVALID_CONTENT_MODERATION_BLOCK_STATUS",
                "拦截 HTTP 状态码必须在 400-599 之间",
            ));
        }
        self.block_message = self.block_message.trim().to_owned();
        if self.block_message.is_empty() {
            self.block_message = BLOCK_MESSAGE.into();
        }
        self.ban_threshold = bounded(self.ban_threshold, 10, i64::MAX);
        self.violation_window_hours = bounded(self.violation_window_hours, 720, i64::MAX);
        self.hit_retention_days = bounded(self.hit_retention_days, 180, 3650);
        self.non_hit_retention_days = bounded(self.non_hit_retention_days, 3, 3);
        self.group_ids.retain(|v| !v.is_empty());
        self.group_ids.sort();
        self.group_ids.dedup();
        self.blocked_keywords = names(std::mem::take(&mut self.blocked_keywords), 10000);
        self.keyword_blocking_mode = match self.keyword_blocking_mode.trim() {
            "keyword_only" => "keyword_only",
            "api_only" => "api_only",
            _ => "keyword_and_api",
        }
        .into();
        let filter = &mut self.model_filter;
        filter.kind = filter.kind.trim().to_ascii_lowercase();
        if matches!(filter.kind.as_str(), "include" | "exclude") {
            let values = names(filter.models.take().unwrap_or_default(), 1000);
            if require_models && values.is_empty() {
                return Err(invalid(
                    "INVALID_CONTENT_MODERATION_MODEL_FILTER",
                    "指定或排除模型时至少需要配置 1 个模型",
                ));
            }
            filter.models = Some(values);
        } else {
            filter.kind = "all".into();
            filter.models = None;
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Config {
    pub(super) engine: String,
    pub(super) policy: Policy,
    pub(super) profiles: BTreeMap<String, Profile>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            engine: "openai".into(),
            policy: Policy::default(),
            profiles: ["openai", "typesafe"]
                .into_iter()
                .map(|engine| (engine.into(), Profile::new(engine)))
                .collect(),
        }
    }
}
#[derive(Default, Deserialize)]
struct Update {
    engine: Option<String>,
    engine_configs: Option<BTreeMap<String, ProfilePatch>>,
    #[serde(flatten)]
    selected: ProfilePatch,
}
impl Config {
    pub(super) fn update(&mut self, patch: Value) -> Result<Vec<String>, Fault> {
        self.apply(patch, true)
    }
    pub(super) fn apply(
        &mut self,
        patch: Value,
        require_models: bool,
    ) -> Result<Vec<String>, Fault> {
        let input: Update = serde_json::from_value::<Option<Update>>(patch.clone())
            .map_err(|_| invalid_body())?
            .unwrap_or_default();
        if let Some(name) = input.engine {
            if !self.profiles.contains_key(&name) {
                return Err(invalid(
                    "INVALID_CONTENT_MODERATION_ENGINE",
                    "invalid content moderation engine",
                ));
            }
            self.engine = name;
        }
        self.policy.update(&patch, require_models)?;
        let mut proxies = vec![];
        for (name, fields) in std::iter::once((self.engine.clone(), input.selected))
            .chain(input.engine_configs.unwrap_or_default())
        {
            let profile = self
                .profiles
                .get_mut(&name)
                .ok_or_else(|| invalid("INVALID_CONTENT_MODERATION_ENGINE", "内容审计引擎无效"))?;
            profile.update(&name, fields)?;
            proxies.extend(profile.proxy_id.clone());
        }
        proxies.extend(self.profiles["openai"].proxy_id.clone());
        Ok(proxies)
    }
    pub(super) fn required_groups(&self) -> &[String] {
        if self.policy.all_groups {
            &[]
        } else {
            &self.policy.group_ids
        }
    }
    pub(super) fn view(&self, health: &super::health::Health) -> Value {
        let mut shared = json!(self.policy);
        for field in ["group_ids", "blocked_keywords"] {
            if shared[field].as_array().is_some_and(Vec::is_empty) {
                shared[field] = Value::Null;
            }
        }
        let mut profiles = serde_json::Map::new();
        for (name, profile) in &self.profiles {
            let mut view = profile.view(name, health);
            view.extend(shared.as_object().expect("policy object").clone());
            profiles.insert(name.clone(), Value::Object(view));
        }
        let mut view = profiles[&self.engine].clone();
        view["engine_configs"] = Value::Object(profiles);
        view
    }
}

pub(super) struct Hit<'a> {
    pub keyword: &'a str,
    pub text: String,
}
impl Config {
    pub(super) fn keyword_in_scope(&self, group: Option<&str>, model: &str) -> bool {
        self.policy.mode == "pre_block"
            && self.policy.keyword_blocking_mode != "api_only"
            && self.in_scope(group, model)
    }
    pub(super) fn in_scope(&self, group: Option<&str>, model: &str) -> bool {
        let p = &self.policy;
        if !p.enabled
            || p.mode == "off"
            || (!p.all_groups && !p.group_ids.iter().any(|id| Some(id.as_str()) == group))
        {
            return false;
        }
        let model = model.trim().to_lowercase();
        let listed = p
            .model_filter
            .models
            .iter()
            .flatten()
            .any(|s| s.to_lowercase() == model);
        match p.model_filter.kind.as_str() {
            "include" => listed,
            "exclude" => !listed,
            _ => true,
        }
    }
    pub(super) fn keyword_hit(&self, text: String) -> Option<Hit<'_>> {
        let p = &self.policy;
        let lower = text.to_lowercase();
        let keyword = p
            .blocked_keywords
            .iter()
            .find(|word| lower.contains(&word.to_lowercase()))?;
        Some(Hit { keyword, text })
    }
}

pub(super) fn normalized_text(prompt: &str) -> String {
    prompt
        .split_whitespace()
        .enumerate()
        .flat_map(|(i, part)| (i != 0).then_some(' ').into_iter().chain(part.chars()))
        .take(12000)
        .collect()
}
