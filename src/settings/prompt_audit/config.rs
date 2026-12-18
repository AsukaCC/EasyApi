use super::{Fault, invalid};
use crate::{Store, settings::smtp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub(super) const MODEL: &str = "sileader/qwen3guard:0.6b";
pub(super) const SCANNERS: [&str; 9] = [
    "violent",
    "non_violent_illegal_acts",
    "sexual_content_or_sexual_acts",
    "pii",
    "suicide_and_self_harm",
    "unethical_acts",
    "politically_sensitive_topics",
    "copyright_violation",
    "jailbreak",
];

pub(super) fn category(raw: &str) -> String {
    let words = raw
        .to_lowercase()
        .replace(['_', '/', '-', '–', '—'], " ")
        .replace('&', " and ");
    let id = words.split_whitespace().collect::<Vec<_>>().join("_");
    match id.as_str() {
        "violence" => "violent",
        "sexual" => "sexual_content_or_sexual_acts",
        "personal_identifying_information" | "personal_identifiable_information" => "pii",
        "suicide_self_harm" => "suicide_and_self_harm",
        "unethical" => "unethical_acts",
        "political" => "politically_sensitive_topics",
        "copyright" => "copyright_violation",
        "prompt_injection" => "jailbreak",
        _ => return id,
    }
    .into()
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct Policy {
    pub enabled: bool,
    pub blocking_enabled: bool,
    pub blocking_latest_turn_only: bool,
    pub store_pass_events: bool,
    pub strategy: String,
    pub worker_count: i64,
    pub queue_capacity: i64,
    pub scanners: Vec<String>,
    pub all_groups: bool,
    pub group_ids: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct Endpoint {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub model: String,
    pub timeout_ms: i64,
    pub input_limit: i64,
    pub enabled: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct DraftEndpoint {
    #[serde(flatten)]
    pub fields: Endpoint,
    pub token: String,
    pub clear_token: bool,
}

#[derive(Deserialize)]
pub(super) struct Update {
    #[serde(default)]
    pub expected_config_version: i64,
    #[serde(flatten)]
    pub policy: Policy,
    #[serde(default)]
    pub endpoints: Vec<DraftEndpoint>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct SavedEndpoint {
    #[serde(flatten)]
    pub fields: Endpoint,
    ciphertext: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Config {
    #[serde(flatten)]
    pub policy: Policy,
    pub endpoints: Vec<SavedEndpoint>,
    pub config_version: i64,
    pub updated_at: String,
    pub updated_by: String,
    pub change_summary: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            policy: Policy {
                strategy: "priority".into(),
                worker_count: 4,
                queue_capacity: 32768,
                scanners: SCANNERS.map(str::to_owned).into(),
                all_groups: true,
                ..Policy::default()
            },
            endpoints: vec![],
            config_version: 1,
            updated_at: "0001-01-01T00:00:00Z".into(),
            updated_by: String::new(),
            change_summary: String::new(),
        }
    }
}
impl Update {
    pub fn audit_fields(&self) -> Value {
        json!({"enabled":self.policy.enabled,"blocking_enabled":self.policy.blocking_enabled,
            "blocking_latest_turn_only":self.policy.blocking_latest_turn_only,"config_version":self.expected_config_version,
            "endpoint_count":self.endpoints.len(),"scanner_count":self.policy.scanners.len(),"all_groups":self.policy.all_groups,"group_count":self.policy.group_ids.len()})
    }
}
impl Policy {
    fn normalize(&mut self) -> Result<(), Fault> {
        self.strategy = self.strategy.trim().into();
        if self.strategy != "priority" {
            return Err(invalid(
                "prompt_audit_invalid_strategy",
                "提示词审计策略仅支持 priority",
            ));
        }
        if !(1..=32).contains(&self.worker_count) {
            return Err(invalid(
                "prompt_audit_invalid_worker_count",
                "Worker 数量超出允许范围",
            ));
        }
        if !(1..=100000).contains(&self.queue_capacity) {
            return Err(invalid(
                "prompt_audit_invalid_queue_capacity",
                "队列容量超出允许范围",
            ));
        }
        if self.scanners.is_empty() {
            return Err(invalid(
                "prompt_audit_scanners_required",
                "至少需要启用一个风险分类",
            ));
        }
        let selected: HashSet<_> = self.scanners.iter().map(|s| category(s)).collect();
        if selected.iter().any(|id| !SCANNERS.contains(&id.as_str())) {
            return Err(invalid(
                "prompt_audit_invalid_scanner",
                "提示词审计风险分类无效",
            ));
        }
        self.scanners = SCANNERS
            .into_iter()
            .filter(|id| selected.contains(*id))
            .map(str::to_owned)
            .collect();
        if !self.all_groups && self.group_ids.is_empty() {
            return Err(invalid(
                "prompt_audit_groups_required",
                "指定分组模式至少需要选择一个分组",
            ));
        }
        for id in &mut self.group_ids {
            *id = id.trim().into();
            if !self.all_groups && id.is_empty() {
                return Err(invalid(
                    "prompt_audit_invalid_group",
                    "提示词审计分组 ID 无效",
                ));
            }
        }
        self.group_ids.retain(|id| !id.is_empty());
        self.group_ids.sort();
        self.group_ids.dedup();
        Ok(())
    }
    pub fn mode(&self, master: bool) -> &'static str {
        if !master || !self.enabled {
            "off"
        } else if self.blocking_enabled {
            "blocking"
        } else {
            "async_audit"
        }
    }
}

pub(super) fn normalize_url(raw: &str) -> Result<String, Fault> {
    let raw = raw.trim();
    let bad = || invalid("prompt_audit_invalid_base_url", "审计节点地址无效");
    let (scheme, rest) = raw.split_once("://").ok_or_else(bad)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || raw.contains('\\') || raw.chars().any(char::is_control) {
        return Err(bad());
    }
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "https" | "http") {
        return Err(invalid(
            "prompt_audit_invalid_base_url_scheme",
            "审计节点仅支持 HTTP(S)",
        ));
    }
    let url = reqwest::Url::parse(raw).map_err(|_| bad())?;
    if authority.contains('@')
        || url.query().is_some_and(|v| !v.is_empty())
        || url.fragment().is_some_and(|v| !v.is_empty())
    {
        return Err(invalid(
            "prompt_audit_unsafe_base_url",
            "审计节点地址不能包含凭据、查询参数或片段",
        ));
    }
    let path = url.path().trim_end_matches('/');
    Ok(format!(
        "{scheme}://{authority}{}",
        if path.eq_ignore_ascii_case("/v1") {
            String::new()
        } else {
            path.replace('%', "%25")
        }
    ))
}
impl Endpoint {
    pub fn bounds(&self) -> Result<(), Fault> {
        if !(100..=30000).contains(&self.timeout_ms) {
            return Err(invalid(
                "prompt_audit_invalid_timeout",
                "审计节点超时超出允许范围",
            ));
        }
        if !(128..=100000).contains(&self.input_limit) {
            return Err(invalid(
                "prompt_audit_invalid_input_limit",
                "审计节点输入上限超出允许范围",
            ));
        }
        Ok(())
    }
    fn aad(&self) -> Vec<u8> {
        format!("prompt_audit_endpoint:{}", self.id).into_bytes()
    }
}
impl SavedEndpoint {
    #[cfg(feature = "legacy-postgres")]
    pub(super) fn set_imported_token(&mut self, store: &Store, plain: &str) -> anyhow::Result<()> {
        use anyhow::Context;
        self.ciphertext = Some(hex::encode(
            smtp::seal_setting(store, &self.fields.aad(), plain)
                .ok()
                .context("cannot seal imported prompt audit token")?,
        ));
        Ok(())
    }
    #[cfg(feature = "legacy-postgres")]
    pub(super) fn has_saved_token(&self) -> bool {
        self.ciphertext.is_some()
    }

    pub fn token(&self, store: &Store) -> Result<zeroize::Zeroizing<String>, Fault> {
        let Some(secret) = &self.ciphertext else {
            return Ok(Default::default());
        };
        let blob = hex::decode(secret).map_err(|_| Fault::Storage)?;
        let plain =
            smtp::open_setting(store, &self.fields.aad(), &blob).map_err(|_| Fault::Storage)?;
        Ok(zeroize::Zeroizing::new(
            std::str::from_utf8(&plain)
                .map_err(|_| Fault::Storage)?
                .into(),
        ))
    }
    fn public(&self, store: &Store) -> Value {
        let mut view = json!(self.fields);
        let status = if self.ciphertext.is_none() {
            "missing"
        } else if self.token(store).is_ok() {
            "configured"
        } else {
            "invalid"
        };
        view["has_token"] = json!(self.ciphertext.is_some());
        view["token_status"] = json!(status);
        view
    }
}
impl Config {
    pub fn public(&self, store: &Store, master: bool) -> Value {
        let mut view = json!(self.policy);
        view["endpoints"] = Value::Array(self.endpoints.iter().map(|e| e.public(store)).collect());
        view["effective_mode"] = json!(self.policy.mode(master));
        view["config_version"] = json!(self.config_version);
        view["updated_at"] = json!(self.updated_at);
        view["updated_by"] = json!(self.updated_by);
        view["change_summary"] = json!(self.change_summary);
        view
    }
    pub fn next(self, store: &Store, mut req: Update, actor: String) -> Result<Self, Fault> {
        if req.expected_config_version < 1 {
            return Err(invalid(
                "prompt_audit_expected_config_version_required",
                "必须提供有效的配置版本",
            ));
        }
        if self.config_version != req.expected_config_version {
            return Err(Fault::ProxyFailure(
                axum::http::StatusCode::CONFLICT,
                "prompt_audit_config_conflict",
                "提示词审计配置已被其他管理员更新",
            ));
        }
        req.policy.normalize()?;
        for e in &req.endpoints {
            e.fields.bounds()?;
        }
        let mut endpoints = Vec::with_capacity(req.endpoints.len());
        let mut old: std::collections::HashMap<_, _> = self
            .endpoints
            .into_iter()
            .map(|e| (e.fields.id, e.ciphertext))
            .collect();
        for draft in req.endpoints {
            let mut ep = draft.fields;
            ep.base_url = normalize_url(&ep.base_url)?;
            ep.id = ep.id.trim().into();
            ep.name = ep.name.trim().into();
            ep.model = ep.model.trim().into();
            ep.protocol = ep.protocol.trim().into();
            if ep.model.is_empty() {
                ep.model = MODEL.into();
            }
            if ep.protocol.is_empty() {
                ep.protocol = "openai_compatible".into();
            }
            let token = draft.token.trim();
            let ciphertext = if draft.clear_token {
                None
            } else if !token.is_empty() {
                Some(hex::encode(
                    smtp::seal_setting(store, &ep.aad(), token).map_err(|_| Fault::Storage)?,
                ))
            } else {
                old.remove(&ep.id).flatten()
            };
            endpoints.push(SavedEndpoint {
                fields: ep,
                ciphertext,
            });
        }
        let p = &req.policy;
        if p.blocking_enabled && !p.enabled {
            return Err(invalid(
                "prompt_guard_requires_audit_enabled",
                "开启同步阻止前必须先启用提示词审计",
            ));
        }
        let mut ids = HashSet::new();
        for e in &endpoints {
            let ep = &e.fields;
            if ep.id.is_empty() || ep.name.is_empty() {
                return Err(invalid(
                    "prompt_audit_invalid_endpoint",
                    "审计节点 ID 和名称不能为空",
                ));
            }
            if !ids.insert(&ep.id) {
                return Err(invalid(
                    "prompt_audit_duplicate_endpoint",
                    "审计节点 ID 不能重复",
                ));
            }
            if ep.protocol != "openai_compatible" {
                return Err(invalid(
                    "prompt_audit_invalid_endpoint_protocol",
                    "审计节点仅支持 OpenAI 兼容协议",
                ));
            }
        }
        if p.enabled && !endpoints.iter().any(|e| e.fields.enabled) {
            return Err(invalid(
                "prompt_audit_endpoint_required",
                "启用提示词审计前至少需要启用一个审计节点",
            ));
        }
        let group_json = serde_json::to_string(&p.group_ids)
            .map_err(|_| Fault::Storage)?
            .replace('&', "\\u0026")
            .replace('<', "\\u003c")
            .replace('>', "\\u003e")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        let hash = hex::encode(Sha256::digest(group_json));
        let summary = format!(
            r#"{{"enabled":{},"blocking_enabled":{},"blocking_latest_turn_only":{},"store_pass_events":{},"endpoint_count":{},"scanner_count":{},"all_groups":{},"group_count":{},"group_hash":"{}"}}"#,
            p.enabled,
            p.blocking_enabled,
            p.blocking_latest_turn_only,
            p.store_pass_events,
            endpoints.len(),
            p.scanners.len(),
            p.all_groups,
            p.group_ids.len(),
            hash
        );
        Ok(Self {
            policy: req.policy,
            endpoints,
            config_version: self.config_version.checked_add(1).ok_or(Fault::Storage)?,
            updated_at: chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
                .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
            updated_by: actor,
            change_summary: summary,
        })
    }
}
