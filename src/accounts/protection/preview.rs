//! Read the account and its saved policy under the same snapshot as the permission check.
use super::{
    AdminCredential, Error, Object, Path, Reply, ScopedPermission, State, Store, Value, enabled,
    integer, json, profile, proxies, repo,
};
use crate::accounts::crypto;
use axum::extract::RawQuery;

pub(super) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
) -> Reply {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    let id = id.trim();
    if id.is_empty() {
        return Err(Error::Bad("Invalid account ID").into());
    }
    let mode = super::requested_mode(query.as_deref());
    let desired = super::selected_profile(&mode)?;
    let row = repo::load(&mut tx, id).await?;
    let fields = crypto::open(&store.1, id, &row.envelope)?;
    let result = describe(id, &row, &fields.extra.unwrap_or_default(), desired);
    tx.commit().await.map_err(Error::from)?;
    Ok(proxies::success(result))
}

fn describe(id: &str, row: &repo::Account, extra: &Object, desired: &Value) -> Value {
    let marker = extra.get("anti_degrade").unwrap_or(&Value::Null);
    let marked = marker["enabled"] == true;
    let saved = marker["mode"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("mode1");
    // Imported extras are arbitrary JSON. Only expose known enum values in diagnostics.
    let saved = if saved == "generic" || profile(saved).is_some() {
        saved
    } else {
        "unknown"
    };
    let version = integer(&marker["policy_version"]).unwrap_or_default();
    let mode1 = marked && marker["mode"] == "mode1" && matches!(version, 2 | 3);
    let active = enabled(extra);
    let oauth = matches!(row.account_type.as_str(), "oauth" | "setup-token");
    let openai = oauth && row.platform == "openai";
    let random = extra.get("proxy_mode").is_some_and(|v| v == "random");
    let tls_enabled = oauth
        && matches!(row.platform.as_str(), "openai" | "anthropic")
        && extra.get("enable_tls_fingerprint").and_then(Value::as_bool) == Some(true);
    let saved_profile = profile(saved);
    let configured = if active && mode1 && version == 2 && tls_enabled {
        "nodejs24"
    } else if let Some(tls) = saved_profile
        .filter(|_| active)
        .and_then(|p| p["tls_profile"].as_str())
    {
        tls
    } else if tls_enabled {
        extra
            .get("tls_fingerprint_builtin")
            .and_then(Value::as_str)
            .filter(|v| matches!(*v, "nodejs22" | "nodejs24"))
            .unwrap_or("account_template")
    } else {
        "standard"
    };
    let identity = extra
        .get("codex_fingerprint_mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| openai && matches!(*v, "device" | "session" | "full"))
        .unwrap_or("off");
    let seed_ready = seed_ready(extra);
    let integrity = match super::Check::effective(&row.platform, &row.account_type, extra) {
        Some(super::Check::Observe) => "observe",
        Some(super::Check::Enforce) => "enforce",
        None => "off",
    };
    let concurrency = super::effective_concurrency(Some(extra), row.concurrency);
    let mut projection = json!({});
    super::project(Some(extra), &mut projection);
    let projected = projection["protection_mode"].as_str().unwrap_or("disabled");
    let strategy = if matches!(projected, "disabled" | "generic") || profile(projected).is_some() {
        projected
    } else {
        "unknown"
    };
    let mut runtime = json!({"strategy":strategy, "policy_version":version, "identity_mode":identity,
        "configured_tls":configured, "effective_tls":"standard", "observed":false, "concurrency":concurrency,
        "account_revision":row.updated_at, "proxy_mode":if random {"random"} else {"fixed"}, "integrity_mode":integrity});
    if configured != "standard" {
        runtime["effective_tls"] = "unverified".into();
        runtime["tls_reason"] = "此服务尚未启用所配置的专用传输".into();
    }
    if let Some(proxy_id) = &row.proxy_id {
        runtime["proxy_id"] = json!(proxy_id);
    }
    let requested = desired["id"].as_str().expect("strategy id");
    let mut out = json!({"account_id":id,"enabled":marked,"eligible":false,"active_mode":"",
        "policy_version":0,"identity_ready":false,"tls_profile":"","issues":null,"changes":[],"runtime":runtime});
    if requested == "native_baseline" {
        out["tls_profile"] = "account".into();
        if marked {
            out["active_mode"] = saved.into();
            out["eligible"] = active.into();
            out["changes"] = json!([{"key":"strategy","from":saved,"to":"native_baseline","note":"切换为原生基线；需要管理员确认关闭保护"}]);
            out["reason"] = if active {
                "原生基线不会写入新的保护配置"
            } else {
                "保护开关与历史快照不一致，请核对账号配置"
            }
            .into();
        } else {
            out["reason"] = "当前已是原生基线".into();
        }
        return out;
    }
    let mode_one = requested == "mode1";
    if mode_one {
        out["issues"] = json!([]);
        out["identity_ready"] = seed_ready.into();
        out["tls_profile"] = if marked && version == 2 && tls_enabled {
            "nodejs24"
        } else {
            "standard"
        }
        .into();
        if marked {
            out["active_mode"] = saved.into();
            out["policy_version"] = version.into();
        }
    }
    let issue = if mode_one && (!openai || row.parent_account_id.is_some()) {
        Some("模式一仅支持独立 OpenAI OAuth / Setup Token 账号")
    } else if mode_one && random {
        Some("请先为账号选择固定代理或直连，再启用模式一")
    } else {
        eligibility_issue(row, extra, desired)
    };
    if let Some(reason) = issue {
        out["reason"] = reason.into();
        return out;
    }
    if marked {
        out["active_mode"] = saved.into();
    }
    out["identity_ready"] = seed_ready.into();
    if !mode_one {
        let effective = if marked {
            profile(saved)
        } else {
            Some(desired)
        };
        out["tls_profile"] = effective
            .and_then(|p| p["tls_profile"].as_str())
            .unwrap_or("")
            .into();
    }
    if mode_one
        && marked
        && saved == "mode1"
        && let Some((reason, issues)) = mode1_problem(extra)
    {
        out["reason"] = reason.into();
        out["issues"] = json!(issues);
        return out;
    }
    if marked && saved == requested && (!mode_one || version == 3) {
        out["reason"] = if mode_one {
            "已启用兼容保护 v3：稳定设备身份、会话隔离、并发上限和请求完整性检查；不保证上游模型质量"
        } else {
            "already enabled, can revert"
        }.into();
        return out;
    }
    out["reason"] = "此服务可读取已保存的专用策略，尚不支持应用此策略".into();
    out
}

fn seed_ready(extra: &Object) -> bool {
    extra
        .get("codex_fingerprint_seed")
        .and_then(Value::as_str)
        .map(str::trim)
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok_and(|u| !u.is_nil() && u.to_string() == s))
}

pub(super) fn mode1_problem(extra: &Object) -> Option<(&'static str, Vec<&'static str>)> {
    let marker = extra.get("anti_degrade")?;
    let version = integer(&marker["policy_version"]);
    if marker["mode"] != "mode1" || !matches!(version, Some(2 | 3)) {
        return Some(("当前模式一配置无效，请先还原后重新配置", Vec::new()));
    }
    if version == Some(2) {
        return (!marker["prev"].is_object()).then(|| {
            (
                "v2 原始配置快照缺失，无法安全升级；请先修复账号快照",
                Vec::new(),
            )
        });
    }
    let issues = mode1_issues(extra);
    (!issues.is_empty()).then_some(("配置异常，请还原后重新配置", issues))
}

fn mode1_issues(extra: &Object) -> Vec<&'static str> {
    let mut issues = Vec::new();
    if !seed_ready(extra) {
        issues.push("账号持久身份种子缺失或无效");
    }
    if extra
        .get("codex_fingerprint_mode")
        .and_then(Value::as_str)
        .map(str::trim)
        != Some("device")
    {
        issues.push("模式一必须保留独立会话，仅固定设备身份");
    }
    if extra
        .get("anti_degrade")
        .and_then(|m| integer(&m["max_concurrency"]))
        .unwrap_or_default()
        < 1
    {
        issues.push("保护并发上限无效，请还原后重新配置");
    }
    issues
}

pub(super) fn eligibility_issue(
    row: &repo::Account,
    extra: &Object,
    desired: &Value,
) -> Option<&'static str> {
    let oauth = matches!(row.account_type.as_str(), "oauth" | "setup-token");
    let openai = oauth && row.platform == "openai";
    if row.parent_account_id.is_some() {
        Some("影子账号仅支持通用并发保护，请在母账号配置身份策略")
    } else if extra.get("proxy_mode").is_some_and(|v| v == "random") {
        Some("请先选择固定代理或直连，再应用身份保护策略")
    } else if desired["requires_openai_oauth"] == true && !openai {
        Some("该策略仅支持 OpenAI OAuth / Setup Token 账号")
    } else if desired["id"] == "legacy"
        && !(oauth && matches!(row.platform.as_str(), "openai" | "anthropic"))
    {
        Some("初代兼容仅支持 OpenAI / Anthropic OAuth 或 Setup Token；此账号请使用通用并发保护")
    } else {
        None
    }
}
