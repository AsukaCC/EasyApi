//! Admin settings and per-user service tier evaluation for native OpenAI API key accounts.
use super::{Error, decode_rules};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::collections::HashSet;

pub(super) const KEY: &str = "openai_fast_policy_settings";

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type, serde::Serialize)]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub(crate) enum ServiceTier {
    Auto,
    Default,
    Scale,
    Priority,
    Ultrafast,
    Flex,
}

impl ServiceTier {
    pub(crate) fn normalize(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if raw.eq_ignore_ascii_case("fast") {
            return Some(Self::Priority);
        }
        [
            Self::Auto,
            Self::Default,
            Self::Scale,
            Self::Priority,
            Self::Ultrafast,
            Self::Flex,
        ]
        .into_iter()
        .find(|tier| raw.eq_ignore_ascii_case(tier.name()))
    }

    pub(crate) fn cheaper(
        requested: Option<Self>,
        observed: Option<Self>,
        ignore_default: bool,
    ) -> Option<Self> {
        let rank = |tier| match tier {
            Some(Self::Flex) => 0,
            Some(Self::Priority) => 2,
            Some(Self::Ultrafast) => 3,
            _ => 1,
        };
        observed.filter(|tier| {
            !(ignore_default && *tier == Self::Default) && rank(Some(*tier)) < rank(requested)
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Default => "default",
            Self::Scale => "scale",
            Self::Priority => "priority",
            Self::Ultrafast => "ultrafast",
            Self::Flex => "flex",
        }
    }
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Rule {
    service_tier: String,
    action: String,
    scope: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    user_ids: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    error_message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    model_whitelist: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    fallback_action: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    fallback_error_message: String,
}

#[derive(Default, PartialEq, Serialize)]
pub(crate) struct Policy {
    rules: Vec<Rule>,
}

pub(super) fn take_changes(body: &mut Map<String, Value>) -> Result<Option<Policy>, Error> {
    let Some(value) = body.remove(KEY).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let mut policy = Policy {
        rules: decode_rules(value).ok_or(Error::BadInput)?,
    };
    policy.validate().map_err(Error::FastPolicy)?;
    Ok(Some(policy))
}

impl Policy {
    pub(super) fn stored(raw: Option<&str>) -> Self {
        let rules = raw
            .and_then(|s| serde_json::from_str(s).ok())
            .and_then(decode_rules)
            .unwrap_or_default();
        Self { rules }
    }

    pub(crate) async fn load(conn: &mut SqliteConnection) -> Result<Self, sqlx::Error> {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT openai_fast_policy_settings FROM panel_settings WHERE singleton=1",
        )
        .fetch_one(conn)
        .await?;
        Ok(Self::stored(raw.as_deref()))
    }

    pub(super) async fn save(&self, conn: &mut SqliteConnection) -> Result<(), Error> {
        sqlx::query("UPDATE panel_settings SET openai_fast_policy_settings=? WHERE singleton=1")
            .bind(serde_json::to_string(self).map_err(|_| Error::Unavailable)?)
            .execute(conn)
            .await?;
        Ok(())
    }

    fn validate(&mut self) -> Result<(), String> {
        let action = |a: &str| matches!(a, "block" | "filter" | "pass" | "force_priority");
        for (i, r) in self.rules.iter_mut().enumerate() {
            let tier = r.service_tier.trim().to_ascii_lowercase();
            r.service_tier = match tier.as_str() {
                "" => "all".into(),
                "all" | "flex" | "priority" | "ultrafast" => tier,
                _ => {
                    return Err(format!(
                        "rule[{i}]: invalid service_tier {:?}",
                        r.service_tier
                    ));
                }
            };
            if !action(&r.action) {
                return Err(format!("rule[{i}]: invalid action {:?}", r.action));
            }
            if !matches!(r.scope.as_str(), "all" | "oauth" | "apikey" | "bedrock") {
                return Err(format!("rule[{i}]: invalid scope {:?}", r.scope));
            }
            let mut users = HashSet::new();
            for (j, id) in r.user_ids.iter().enumerate() {
                if id.is_empty() {
                    return Err(format!("rule[{i}]: user_ids[{j}] must be positive"));
                }
                if !users.insert(id) {
                    return Err(format!("rule[{i}]: user_ids[{j}] duplicates user_id {id}"));
                }
            }
            for (j, pattern) in r.model_whitelist.iter_mut().enumerate() {
                *pattern = pattern.trim().to_owned();
                if pattern.is_empty() {
                    return Err(format!("rule[{i}]: model_whitelist[{j}] cannot be empty"));
                }
            }
            if !r.fallback_action.is_empty() && !action(&r.fallback_action) {
                return Err(format!(
                    "rule[{i}]: invalid fallback_action {:?}",
                    r.fallback_action
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn wire_tier(
        &self,
        user: &str,
        model: &str,
        raw: Option<&Value>,
        forced: Option<ServiceTier>,
        oauth: bool,
    ) -> Result<Option<Value>, String> {
        let tier = forced.or_else(|| raw.and_then(Value::as_str).and_then(ServiceTier::normalize));
        match tier {
            Some(tier) => Ok(self
                .direct(user, model, tier, oauth)?
                .map(|v| serde_json::json!(v))),
            None => Ok(raw.cloned()),
        }
    }

    pub(crate) fn direct(
        &self,
        user: &str,
        model: &str,
        tier: ServiceTier,
        oauth: bool,
    ) -> Result<Option<ServiceTier>, String> {
        let matches = |r: &&Rule| {
            let configured = r.service_tier.trim();
            (match r.scope.as_str() {
                "oauth" => oauth,
                "apikey" => !oauth,
                "bedrock" => false,
                _ => true,
            }) && (configured.is_empty()
                || configured.eq_ignore_ascii_case("all")
                || configured.eq_ignore_ascii_case(tier.name()))
        };
        let mut rules = self.rules.iter().filter(matches);
        let rule = rules
            .clone()
            .find(|r| r.user_ids.iter().any(|id| id == user))
            .or_else(|| rules.find(|r| r.user_ids.is_empty()));
        let Some(r) = rule else { return Ok(Some(tier)) };
        let (action, msg) = if super::matches_model_whitelist(&r.model_whitelist, model) {
            (&r.action, &r.error_message)
        } else {
            (&r.fallback_action, &r.fallback_error_message)
        };
        match action.as_str() {
            "filter" => Ok(None),
            "force_priority" => Ok(Some(ServiceTier::Priority)),
            "block" if msg.is_empty() => Err(format!(
                "openai service_tier={} is not allowed for model {model}",
                tier.name()
            )),
            "block" => Err(msg.clone()),
            _ => Ok(Some(tier)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_rules_apply_to_the_matching_owner_scope_and_model_in_order() {
        let p = Policy::stored(Some(
            r#"{"rules":[
            {"scope":"all","action":"force_priority","service_tier":"all"},
            {"scope":"oauth","user_ids":["one"],"action":"filter"},
            {"scope":"apikey","user_ids":["one"],"action":"block","model_whitelist":["gpt-*"],"fallback_action":"filter"},
            {"scope":"all","user_ids":["one"],"action":"pass"}
        ]}"#,
        ));
        let flex = ServiceTier::normalize(" FLeX ").unwrap();
        assert_eq!(
            ServiceTier::normalize(" FAST "),
            Some(ServiceTier::Priority)
        );
        assert_eq!(ServiceTier::normalize("custom"), None);
        assert_eq!(
            p.wire_tier("one", "gpt-test", None, Some(flex), true)
                .unwrap(),
            None
        );
        assert_eq!(
            p.direct("one", "gpt-test", flex, false).unwrap_err(),
            "openai service_tier=flex is not allowed for model gpt-test"
        );
        assert_eq!(p.direct("one", "other", flex, false).unwrap(), None);
        assert_eq!(
            p.direct("two", "gpt-test", flex, false).unwrap(),
            Some(ServiceTier::Priority)
        );
    }
}

#[test]
fn observed_tier_can_only_lower_the_bill() {
    use ServiceTier::*;
    assert_eq!(
        ServiceTier::cheaper(Some(Priority), Some(Default), false),
        Some(Default)
    );
    assert_eq!(
        ServiceTier::cheaper(Some(Priority), Some(Default), true),
        None
    );
    assert_eq!(
        ServiceTier::cheaper(Some(Ultrafast), Some(Priority), true),
        Some(Priority)
    );
    assert_eq!(ServiceTier::cheaper(None, Some(Flex), true), Some(Flex));
    assert_eq!(
        ServiceTier::cheaper(Some(Default), Some(Priority), false),
        None
    );
    assert_eq!(ServiceTier::cheaper(Some(Priority), None, false), None);
}
