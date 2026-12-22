use crate::accounts::{dto::Object, openai_claims, refresh::openai};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(super) fn text<'a>(value: &'a Value, paths: &[&str]) -> &'a str {
    paths
        .iter()
        .filter_map(|path| match value.pointer(path)? {
            Value::String(s) => Some(s.trim()),
            Value::Number(n) => Some(n.as_str()),
            _ => None,
        })
        .find(|s| !s.is_empty())
        .unwrap_or("")
}
fn timestamp(value: &Value) -> Option<DateTime<Utc>> {
    let n = match value {
        Value::String(s) => {
            let s = s.trim();
            if let Ok(dt) = s.parse() {
                return Some(dt);
            }
            s.parse::<i64>().ok()?
        }
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|v| v as i64))?,
        _ => return None,
    };
    if n > 1_000_000_000_000 {
        DateTime::from_timestamp_millis(n)
    } else {
        DateTime::from_timestamp(n, 0)
    }
}
fn stamp(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}
pub(super) fn fingerprint(token: &str) -> String {
    hex::encode(Sha256::digest(token.trim().as_bytes()))
}

pub(super) struct Item {
    pub credentials: Object,
    pub extra: Object,
    pub warnings: Vec<String>,
    pub name: String,
    pub expires: Option<i64>,
    pub pause: Option<bool>,
    pub agent: bool,
    token_expiry: Option<DateTime<Utc>>,
}

impl Item {
    pub(super) fn parse(
        raw: Value,
        index: usize,
        now: DateTime<Utc>,
        expires: Option<i64>,
        pause: Option<bool>,
    ) -> Result<Self, String> {
        let mut item = Self {
            credentials: Object::new(),
            extra: Object::new(),
            warnings: vec![],
            name: String::new(),
            expires: expires.filter(|v| *v > 0),
            pause,
            agent: false,
            token_expiry: None,
        };
        item.extra
            .insert("import_source".into(), "codex_session".into());
        item.extra.insert("imported_at".into(), stamp(now).into());
        let nested = ["/agent_identity", "/agentIdentity"]
            .iter()
            .find_map(|p| raw.pointer(p).filter(|v| v.is_object()));
        if nested.is_some()
            || text(&raw, &["/auth_mode", "/authMode"]).eq_ignore_ascii_case("agentIdentity")
        {
            item.agent_identity(nested.unwrap_or(&raw))?;
        } else {
            item.tokens(&raw, index, now)?;
        }
        item.copy(
            &[("subscription_expires_at", &[
                "/subscription_expires_at", "/subscriptionExpiresAt",
                "/account/subscription_expires_at", "/account/subscriptionExpiresAt",
                "/entitlement/expires_at",
            ])],
            &raw,
        );
        if item.name.is_empty() {
            item.name = ["email", "chatgpt_account_id", "chatgpt_user_id"]
                .iter()
                .find_map(|k| item.credentials.get(*k)?.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Codex 导入账号 {index}"));
        }
        Ok(item)
    }

    fn copy(&mut self, fields: &[(&str, &[&str])], raw: &Value) {
        for (key, paths) in fields {
            let s = text(raw, paths);
            if !s.is_empty() {
                self.credentials.entry(*key).or_insert_with(|| s.into());
            }
        }
    }

    fn agent_identity(&mut self, raw: &Value) -> Result<(), String> {
        self.agent = true;
        self.expires = None;
        self.pause = None;
        self.copy(
            &[
                (
                    "agent_runtime_id",
                    &["/agent_runtime_id", "/agentRuntimeId"],
                ),
                (
                    "agent_private_key",
                    &["/agent_private_key", "/agentPrivateKey"],
                ),
                ("chatgpt_account_id", &["/account_id", "/accountId"]),
                ("chatgpt_user_id", &["/chatgpt_user_id", "/chatgptUserId"]),
                ("task_id", &["/task_id", "/taskId"]),
                ("email", &["/email"]),
                ("plan_type", &["/plan_type", "/planType"]),
            ],
            raw,
        );
        if [
            "agent_runtime_id",
            "agent_private_key",
            "chatgpt_account_id",
            "chatgpt_user_id",
        ]
        .iter()
        .any(|k| !self.credentials.contains_key(*k))
        {
            return Err("agent identity 缺少必要字段".into());
        }
        let der = STANDARD
            .decode(self.credentials["agent_private_key"].as_str().unwrap_or(""))
            .map_err(|_| "agent identity private key 格式无效")?;
        ring::signature::Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der)
            .map_err(|_| "agent identity private key 格式无效")?;
        self.credentials
            .insert("auth_mode".into(), "agentIdentity".into());
        let fed = ["/chatgpt_account_is_fedramp", "/chatgptAccountIsFedramp"]
            .iter()
            .find_map(|p| {
                let v = raw.pointer(p)?;
                v.as_bool().or_else(|| match v.as_str()?.trim() {
                    "true" | "True" | "TRUE" | "1" | "t" | "T" => Some(true),
                    "false" | "False" | "FALSE" | "0" | "f" | "F" => Some(false),
                    _ => None,
                })
            })
            .unwrap_or(false);
        self.credentials
            .insert("chatgpt_account_is_fedramp".into(), fed.into());
        if !self.credentials.contains_key("task_id") {
            self.warnings
                .push("未包含 task_id，首次请求会使用现有 runtime 注册新 task".into());
        }
        Ok(())
    }

    fn tokens(&mut self, raw: &Value, index: usize, now: DateTime<Utc>) -> Result<(), String> {
        if !raw.is_string() && !raw.is_object() {
            return Err(format!("第 {index} 条格式不支持"));
        }
        let access = raw.as_str().map(str::trim).unwrap_or_else(|| {
            text(
                raw,
                &[
                    "/tokens/access_token",
                    "/tokens/accessToken",
                    "/access_token",
                    "/accessToken",
                    "/token",
                ],
            )
        });
        let refresh = text(
            raw,
            &[
                "/tokens/refresh_token",
                "/tokens/refreshToken",
                "/refresh_token",
                "/refreshToken",
            ],
        );
        let id = text(
            raw,
            &[
                "/tokens/id_token",
                "/tokens/idToken",
                "/id_token",
                "/idToken",
            ],
        );
        let mut expiry = [
            "/tokens/expires_at",
            "/tokens/expiresAt",
            "/expires_at",
            "/expiresAt",
        ]
        .iter()
        .find_map(|p| timestamp(raw.pointer(p)?));
        if let Some(dt) = expiry
            && dt.timestamp() <= now.timestamp() - 120
        {
            return Err(format!("access_token 已过期: {}", stamp(dt)));
        }
        if access.is_empty() {
            return Err("缺少 accessToken/access_token".into());
        }
        self.credentials
            .insert("access_token".into(), access.into());
        if !refresh.is_empty() {
            self.credentials
                .insert("refresh_token".into(), refresh.into());
            self.credentials
                .insert("client_id".into(), openai::CLIENT_ID.into());
        }
        if !id.is_empty() {
            self.credentials.insert("id_token".into(), id.into());
        }
        self.name = text(raw, &["/name", "/user/name"]).into();
        self.copy(
            &[
                ("email", &["/email", "/user/email"]),
                (
                    "chatgpt_account_id",
                    &[
                        "/chatgpt_account_id",
                        "/chatgptAccountId",
                        "/account_id",
                        "/accountId",
                        "/account/id",
                        "/account/account_id",
                        "/account/chatgpt_account_id",
                    ],
                ),
                (
                    "chatgpt_user_id",
                    &[
                        "/chatgpt_user_id",
                        "/chatgptUserId",
                        "/user_id",
                        "/userId",
                        "/user/id",
                    ],
                ),
                (
                    "plan_type",
                    &[
                        "/plan_type",
                        "/planType",
                        "/account/plan_type",
                        "/account/planType",
                    ],
                ),
                (
                    "organization_id",
                    &["/organization_id", "/organizationId", "/org_id", "/orgId"],
                ),
            ],
            raw,
        );
        for (key, paths) in [
            ("auth_provider", &["/auth_provider", "/authProvider"][..]),
            ("user_image", &["/user/image"]),
            ("user_picture", &["/user/picture"]),
            ("account_structure", &["/account/structure"]),
            ("account_residency_region", &["/account/residencyRegion"]),
            ("compute_residency", &["/account/computeResidency"]),
        ] {
            let v = text(raw, paths);
            if !v.is_empty() {
                self.extra.insert(key.into(), v.into());
            }
        }
        if let Some(dt) = raw.get("expires").and_then(timestamp) {
            self.extra
                .insert("session_expires_at".into(), stamp(dt).into());
        }
        if !text(raw, &["/session_token", "/sessionToken"]).is_empty() {
            self.extra
                .insert("session_token_present".into(), true.into());
            self.warnings
                .push("sessionToken 已忽略，不会作为 OAuth refresh_token 存储".into());
        }
        for (token, is_access) in [(id, false), (access, true)] {
            let Some(claims) = openai_claims::decode::<SessionClaims>(token) else {
                if is_access {
                    self.warnings
                        .push("accessToken 不是可解析 JWT，无法校验过期时间和账号身份".into());
                }
                continue;
            };
            if is_access && let Some(exp) = claims.exp.filter(|t| *t > 0) {
                let dt = DateTime::from_timestamp(exp, 0).ok_or("令牌过期时间超出范围")?;
                if exp < now.timestamp() - 120 {
                    return Err(format!("access_token 已过期: {}", stamp(dt)));
                }
                expiry = Some(dt);
            }
            for (k, v) in claims.metadata.session_fields(claims.sub) {
                if let Some(v) = v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
                    self.credentials.entry(k).or_insert(v.into());
                }
            }
        }
        if expiry.is_none() {
            self.warnings
                .push("无法从 accessToken 解析过期时间，导入后需自行确认令牌有效性".into());
        }
        if refresh.is_empty() {
            self.warnings
                .push("未包含 refresh_token，accessToken 过期后无法自动续期".into());
        }
        self.token_expiry = expiry;
        if let Some(dt) = expiry {
            self.credentials
                .insert("expires_at".into(), stamp(dt).into());
        }
        self.extra
            .insert("access_token_sha256".into(), fingerprint(access).into());
        Ok(())
    }
    pub fn resolve_expiry(&mut self, now: DateTime<Utc>) -> Result<(), String> {
        if !self.agent && !self.credentials.contains_key("refresh_token") {
            let expiry = self.token_expiry;
            let request_expiry = self
                .expires
                .map(|s| DateTime::from_timestamp(s, 0).ok_or("账号过期时间超出范围"))
                .transpose()?;
            let dt=expiry.into_iter().chain(request_expiry).min().ok_or("未包含 refresh_token，且无法解析 accessToken 过期时间；请在第一步设置过期时间后再导入")?;
            if dt.timestamp() <= now.timestamp() - 120 {
                return Err(format!("过期时间已过期: {}", stamp(dt)));
            }
            self.warnings
                .push("未包含 refresh_token，已按 accessToken/账号过期时间设置自动停止调度".into());
            if self.pause == Some(false) {
                self.warnings
                    .push("未包含 refresh_token，已强制开启过期自动暂停".into());
            }
            self.expires = Some(dt.timestamp());
            self.pause = Some(true);
            self.credentials
                .insert("expires_at".into(), stamp(dt).into());
        }
        Ok(())
    }
}
#[derive(serde::Deserialize)]
struct SessionClaims {
    sub: Option<String>,
    exp: Option<i64>,
    #[serde(flatten)]
    metadata: openai_claims::Claims,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn session_cookie_is_discarded_and_only_access_tokens_take_the_earliest_expiry() {
        let now = DateTime::from_timestamp(1000, 0).unwrap();
        let payload = json!({"sub":"user-1","exp":2300,"https://api.openai.com/auth":{"poid":"org","chatgpt_account_id":"workspace"}});
        let token = format!(
            "test.{}.test",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload.to_string())
        );
        let raw = json!({"tokens":{"accessToken":token,"expiresAt":3000},"sessionToken":"fixture-private","user":{"name":"display","email":"user@example.test"}});
        let mut item = Item::parse(raw, 1, now, Some(2000), Some(false))
            .ok()
            .unwrap();
        item.resolve_expiry(now).unwrap();
        assert_eq!(item.name, "display");
        assert_eq!(item.expires, Some(2000));
        assert_eq!(item.pause, Some(true));
        assert_eq!(item.credentials["chatgpt_user_id"], "user-1");
        assert_eq!(item.credentials["organization_id"], "org");
        assert_eq!(item.credentials["expires_at"], "1970-01-01T00:33:20Z");
        assert!(!item.credentials.contains_key("refresh_token"));
        assert!(item.extra["session_token_present"] == true);
        assert!(
            !json!([item.credentials, item.extra, item.warnings])
                .to_string()
                .contains("fixture-private")
        );
    }
    #[test]
    fn imported_agent_identity_requires_a_well_formed_ed25519_private_key() {
        let pkcs8 =
            ring::signature::Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
                .unwrap();
        let now = DateTime::from_timestamp(1000, 0).unwrap();
        let mut raw = json!({"agentIdentity":{"agentPrivateKey":"broken","agentRuntimeId":"runtime","accountId":"workspace","chatgptUserId":"user"}});
        assert!(
            matches!(Item::parse(raw.clone(),1,now,None,None),Err(e) if e=="agent identity private key 格式无效")
        );
        raw["agentIdentity"]["agentPrivateKey"] = STANDARD.encode(pkcs8.as_ref()).into();
        let mut item = Item::parse(raw, 1, now, Some(50), Some(true)).ok().unwrap();
        item.resolve_expiry(now).unwrap();
        assert!(item.agent);
        assert_eq!(item.expires, None);
        assert_eq!(item.pause, None);
        assert_eq!(item.credentials["auth_mode"], "agentIdentity");
        assert_eq!(item.warnings.len(), 1);
    }
}
