use super::cooldown::{bad, save};
use crate::{
    Store,
    auth::{Admin, Error},
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue},
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::HashSet;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Rule {
    beta_token: String,
    action: String,
    scope: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    error_message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    model_whitelist: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    fallback_action: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    fallback_error_message: String,
}

#[derive(Default, Serialize)]
pub(crate) struct Policy {
    rules: Vec<Rule>,
}

impl Policy {
    fn decode(value: Value) -> Option<Self> {
        Some(Self {
            rules: super::decode_rules(value)?,
        })
    }

    fn built_in() -> Self {
        let mut patterns: Vec<String> =
            ["claude-sonnet-5", "claude-sonnet-5-*", "claude-sonnet-5@*"]
                .into_iter()
                .map(String::from)
                .collect();
        patterns.extend(
            [
                "us.", "eu.", "apac.", "jp.", "au.", "us-gov.", "global.", "",
            ]
            .map(|region| format!("{region}anthropic.claude-sonnet-5*")),
        );
        Self {
            rules: vec![
                Rule {
                    beta_token: "fast-mode-2026-02-01".into(),
                    action: "filter".into(),
                    scope: "all".into(),
                    ..Rule::default()
                },
                Rule {
                    beta_token: "context-1m-2025-08-07".into(),
                    action: "pass".into(),
                    scope: "all".into(),
                    model_whitelist: patterns,
                    fallback_action: "filter".into(),
                    ..Rule::default()
                },
            ],
        }
    }

    fn validate(&mut self) -> Result<(), String> {
        let valid = |v: &str| matches!(v, "pass" | "block" | "filter");
        for (i, rule) in self.rules.iter_mut().enumerate() {
            if rule.beta_token.is_empty() {
                return Err(format!("rule[{i}]: beta_token cannot be empty"));
            }
            if !valid(&rule.action) {
                return Err(format!("rule[{i}]: invalid action {:?}", rule.action));
            }
            if !matches!(rule.scope.as_str(), "all" | "apikey" | "oauth" | "bedrock") {
                return Err(format!("rule[{i}]: invalid scope {:?}", rule.scope));
            }
            for (j, pattern) in rule.model_whitelist.iter_mut().enumerate() {
                *pattern = pattern.trim().into();
                if pattern.is_empty() {
                    return Err(format!("rule[{i}]: model_whitelist[{j}] cannot be empty"));
                }
            }
            if !rule.fallback_action.is_empty() && !valid(&rule.fallback_action) {
                return Err(format!(
                    "rule[{i}]: invalid fallback_action {:?}",
                    rule.fallback_action
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn direct(
        &self,
        scope: &str,
        header: &HeaderValue,
        model: &str,
        messages: bool,
    ) -> Result<HeaderValue, String> {
        // HeaderValue may contain obs-text. Preserve its bytes when dropping other tokens.
        let parts: Vec<_> = header
            .as_bytes()
            .split(|b| *b == b',')
            .map(<[u8]>::trim_ascii)
            .collect();
        let mut drop = HashSet::new();
        for rule in &self.rules {
            if matches!(rule.scope.as_str(), "apikey" | "oauth" | "bedrock") && rule.scope != scope
            {
                continue;
            }
            let primary = super::matches_model_whitelist(&rule.model_whitelist, model);
            let (action, msg) = if primary {
                (&rule.action, &rule.error_message)
            } else {
                (&rule.fallback_action, &rule.fallback_error_message)
            };
            match action.as_str() {
                "block"
                    if messages
                        && !rule.beta_token.is_empty()
                        && parts.contains(&rule.beta_token.as_bytes()) =>
                {
                    return Err(if msg.is_empty() {
                        format!("beta feature {} is not allowed", rule.beta_token)
                    } else {
                        msg.clone()
                    });
                }
                "filter" => {
                    drop.insert(rule.beta_token.as_bytes());
                }
                _ => {}
            }
        }
        if drop.is_empty() {
            return Ok(header.clone());
        }
        let kept: Vec<_> = parts
            .iter()
            .copied()
            .filter(|t| !t.is_empty() && !drop.contains(t))
            .collect();
        if kept.len() == parts.len() {
            return Ok(header.clone());
        }
        Ok(HeaderValue::from_bytes(&kept.join(&b',')).expect("substrings of valid header"))
    }
}

pub(crate) async fn load(db: &mut SqliteConnection) -> Result<Policy, sqlx::Error> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT beta_policy_settings FROM panel_settings WHERE singleton=1")
            .fetch_one(db)
            .await?;
    Ok(raw
        .and_then(|v| serde_json::from_str(&v).ok())
        .and_then(Policy::decode)
        .unwrap_or_else(Policy::built_in))
}
pub(super) async fn read(State(store): State<Store>, _: Admin) -> Result<Json<Value>, Error> {
    let mut db = store.0.acquire().await?;
    Ok(super::ok(load(&mut db).await?))
}
pub(super) async fn update(
    State(store): State<Store>,
    headers: HeaderMap,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Error> {
    let claims = store.admin_claims(&headers)?;
    let Some(mut policy) = body.ok().and_then(|Json(v)| Policy::decode(v)) else {
        return Ok(bad("Invalid request: invalid beta policy settings"));
    };
    if let Err(msg) = policy.validate() {
        return Ok(bad(&msg));
    }
    save(
        &store,
        &claims,
        "UPDATE panel_settings SET beta_policy_settings=? WHERE singleton=1",
        json!(policy),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_api_key_preserves_rule_order_and_count_only_filters() {
        let policy = Policy::decode(json!({"rules":[
            {"beta_token":"x","scope":"oauth","action":"block","error_message":"oauth"},
            {"beta_token":"x","scope":"all","action":"filter"},
            {"beta_token":"x","scope":"apikey","action":"pass","model_whitelist":["sonnet-*"],"fallback_action":"block","fallback_error_message":"model denied"},
            {"beta_token":"x","scope":"all","action":"block","error_message":"later"}
        ]})).unwrap();
        let header = HeaderValue::from_static("xx, x ,extra");
        assert_eq!(
            policy.direct("apikey", &header, "other", true).unwrap_err(),
            "model denied"
        );
        assert_eq!(
            policy
                .direct("apikey", &header, "sonnet-dated", true)
                .unwrap_err(),
            "later"
        );
        assert_eq!(
            policy.direct("apikey", &header, "other", false).unwrap(),
            "xx,extra"
        );
        assert_eq!(
            policy.direct("oauth", &header, "other", true).unwrap_err(),
            "oauth"
        );
        let no_match = HeaderValue::from_static("xx, extra");
        assert_eq!(
            policy.direct("apikey", &no_match, "other", true).unwrap(),
            no_match
        );
    }

    #[test]
    fn default_context_beta_matches_sonnet_five_boundaries() {
        let policy = Policy::built_in();
        let header = HeaderValue::from_static("context-1m-2025-08-07,fast-mode-2026-02-01");
        for model in [
            "claude-sonnet-5",
            "claude-sonnet-5-20261101",
            "claude-sonnet-5@20261101",
            "us-gov.anthropic.claude-sonnet-5-v1",
        ] {
            assert_eq!(
                policy.direct("apikey", &header, model, true).unwrap(),
                "context-1m-2025-08-07"
            );
        }
        for model in ["claude-sonnet-50", "claude-sonnet-5.1", "claude-opus-5"] {
            assert!(
                policy
                    .direct("apikey", &header, model, true)
                    .unwrap()
                    .is_empty()
            );
        }
    }
}
