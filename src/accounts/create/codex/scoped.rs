//! Additional restrictions for a resource-scoped management key.
use super::{Input, Request};
pub(super) use crate::accounts::proxy_selection::Selection as Options;
use crate::{
    accounts::{Error, Result},
    settings::ScopedKeyPolicy,
};
use axum::http::StatusCode;
use sqlx::SqliteConnection;

fn invalid(reason: &'static str, message: &'static str) -> Error {
    Error::ProxyFailure(StatusCode::BAD_REQUEST, reason, message)
}

impl Options {
    pub(super) fn validate(&self, req: &Request) -> Result<()> {
        self.validate_id(req.proxy_id.as_deref())?;
        if req.group_ids.is_none() {
            return Err(invalid(
                "SCOPED_CODEX_INPUT",
                "须明确提供 group_ids，不能跳过分组风险检查",
            ));
        }
        if req.concurrency.is_some_and(|v| v < 0)
            || req.priority.is_some_and(|v| v < 0)
            || req.load_factor.is_some_and(|v| !(1..=10000).contains(&v))
            || req
                .rate_multiplier
                .as_ref()
                .is_some_and(|n| crate::groups::account_rate(n).is_none())
        {
            return Err(invalid("SCOPED_CODEX_INPUT", "导入参数无效"));
        }
        for (key, _) in req.credential_extras.iter().flatten() {
            if !matches!(key.as_str(), "base_url" | "model_mapping") {
                return Err(invalid(
                    "SCOPED_CODEX_FIELD",
                    "credential_extras 仅支持独立授权的 base_url 和 model_mapping",
                ));
            }
        }
        for (key, value) in req.extra.iter().flatten() {
            let valid = match key.as_str() {
                "codex_fingerprint_mode" | "openai_oauth_responses_websockets_v2_mode" => {
                    value.is_string()
                }
                "openai_oauth_responses_websockets_v2_enabled" => value.is_boolean(),
                _ => false,
            };
            if !valid {
                return Err(invalid(
                    "SCOPED_CODEX_FIELD",
                    "extra 包含不支持的字段或值类型",
                ));
            }
        }
        Ok(())
    }
}

pub(super) struct Access {
    pub policy: ScopedKeyPolicy,
    pub options: Options,
}

impl Access {
    pub async fn prepare(
        &self,
        db: &mut SqliteConnection,
        id: Option<&str>,
        request: &Request,
        input: &mut Input,
    ) -> Result<bool> {
        let targets = input.group_ids.as_deref().ok_or(Error::Denied)?;
        let current;
        let groups = if let Some(id) = id {
            current=sqlx::query_scalar::<_,String>("SELECT group_id FROM upstream_account_groups WHERE account_id=? ORDER BY priority,group_id").bind(id).fetch_all(&mut *db).await?;
            current.as_slice()
        } else {
            targets
        };
        let allows = |permission| {
            self.policy
                .allows_account(permission, "openai", "oauth", groups)
        };
        let require = |permission| allows(permission).then_some(()).ok_or(Error::Denied);
        let group_allowed = |permission, group: &str| {
            self.policy
                .allows_account_group(permission, "openai", "oauth", groups, group)
        };
        require("accounts.credentials")?;
        require("accounts.schedule")?;
        if input.proxy_id.is_some()
            || !self.options.mode().is_empty()
            || request.extra.as_ref().is_some_and(|m| !m.is_empty())
        {
            require("accounts.network")?;
        }
        for (key, value) in request.credential_extras.iter().flatten() {
            match key.as_str() {
                "base_url" if value.as_str().is_some_and(|s| s.len() <= 65536) => {
                    require("accounts.network")?
                }
                "model_mapping"
                    if value.as_object().is_some_and(|m| {
                        m.iter().all(|(k, v)| {
                            !k.trim().is_empty() && v.as_str().is_some_and(|s| !s.trim().is_empty())
                        })
                    }) && value.to_string().len() <= 65536 =>
                {
                    require("accounts.models.write")?
                }
                _ => return Err(Error::Bad("请求参数无效")),
            }
        }
        let rate = input
            .rate_multiplier
            .as_ref()
            .and_then(crate::groups::account_rate);
        let mut visible = true;
        if let Some(id) = id {
            if let Some(rate) = rate {
                let current: i64 = sqlx::query_scalar(
                    "SELECT rate_units FROM upstream_account_data WHERE account_id=?",
                )
                .bind(id)
                .fetch_one(&mut *db)
                .await?;
                if rate != current {
                    return Err(Error::Denied);
                }
            }
            input.rate_multiplier = None;
            if !targets.is_empty() {
                require("accounts.groups")?;
                let mut merged: Vec<_> = groups
                    .iter()
                    .filter(|g| !group_allowed("accounts.groups", g))
                    .cloned()
                    .collect();
                for target in targets {
                    if !group_allowed("accounts.groups", target) {
                        return Err(Error::Denied);
                    }
                    if !merged.contains(target) {
                        merged.push(target.clone());
                    }
                }
                visible =
                    self.policy
                        .allows_account("accounts.credentials", "openai", "oauth", &merged);
                input.group_ids = Some(merged);
            }
        } else {
            require("accounts.create")?;
            if rate.is_some_and(|v| v != 10000)
                || targets.iter().any(|g| !group_allowed("accounts.create", g))
            {
                return Err(Error::Denied);
            }
        }
        input.proxy_id = self
            .options
            .select(db, input.proxy_id.take(), id.is_none())
            .await?;
        Ok(visible)
    }
}

pub(super) fn message(error: &Error) -> &'static str {
    match error {
        Error::Denied => "操作未授权",
        Error::Bad(_) | Error::ProxyFailure(StatusCode::BAD_REQUEST, _, _) => "请求参数无效",
        Error::ProxyFailure(StatusCode::NOT_FOUND, _, _) | Error::AccountNotFound => "账户不存在",
        _ => "账户服务暂不可用",
    }
}
