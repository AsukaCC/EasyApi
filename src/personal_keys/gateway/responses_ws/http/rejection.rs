//! Only a definitive provider rejection is eligible for another HTTP attempt.
use super::super::{
    Account,
    signals::{Signals, capacity_message},
};
use super::*;
use axum::http::HeaderValue;
use std::time::SystemTime;

pub(in crate::personal_keys::gateway) struct Rejection {
    pub switch: bool,
    pub error: Error,
    pub same_account: u8,
}

// Publish a bounded protocol path and a fixed message. Upstream diagnostics can
// contain private strings even when the provider labels them as parameter names.
pub(super) fn recovery_error(status: u16, context: bool, error: &Value) -> Option<Value> {
    static PARAM: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\A(input|messages|max_output_tokens|previous_response_id|encrypted_content)(\[[0-9]+\]|\.(content|encrypted_content|text|summary))*\z").unwrap()
    });
    let code = error["code"].as_str().unwrap_or_default();
    let (code, message) = if status == 400 && code == "invalid_encrypted_content" {
        (code, "The encrypted content could not be verified.")
    } else if context && matches!(status, 400 | 413 | 500..=599) {
        (
            if code == "context_too_large" {
                code
            } else {
                "context_length_exceeded"
            },
            "Your input exceeds the context window of this model. Please adjust your input and try again.",
        )
    } else {
        return None;
    };
    let mut public = json!({"type":"invalid_request_error","code":code,"message":message});
    if let Some(path) = error["param"]
        .as_str()
        .filter(|v| v.len() <= 128 && PARAM.is_match(v))
    {
        public["param"] = path.into();
    }
    Some(public)
}

// Pinned handleFailoverExhausted forwards only a safe Retry-After header.
// Do not treat arbitrary provider bodies as retry instructions on other failures.
fn failover_retry_after(
    headers: &HeaderMap,
    cap: Option<i64>,
    now: SystemTime,
) -> Option<Box<HeaderValue>> {
    const WEEK: u64 = 7 * 24 * 60 * 60;
    let raw = headers.get(header::RETRY_AFTER)?.to_str().ok()?.trim();
    if raw.is_empty() || raw.len() > 128 || raw.contains(['\r', '\n']) {
        return None;
    }
    let seconds = if raw.bytes().all(|c| c.is_ascii_digit()) {
        raw.parse::<u64>().ok()?
    } else {
        let delay = httpdate::parse_http_date(raw)
            .ok()?
            .duration_since(now)
            .unwrap_or_default();
        if delay > Duration::from_secs(WEEK) {
            return None;
        }
        delay.as_secs() + u64::from(delay.subsec_millis() >= 500)
    };
    if seconds > WEEK {
        return None;
    }
    let limit = cap.filter(|n| *n > 0).unwrap_or(300) as u64;
    let value = if seconds > limit {
        HeaderValue::from(limit)
    } else {
        HeaderValue::from_str(raw).ok()?
    };
    Some(Box::new(value))
}

pub(super) fn checked_retry_after(
    status: u16,
    capacity: bool,
    headers: &HeaderMap,
    body: &Value,
    cap: Option<i64>,
    now: SystemTime,
) -> Option<Box<HeaderValue>> {
    if status != 429 || capacity {
        return None;
    }
    let cap = cap.filter(|n| *n > 0).unwrap_or(300) as u64;
    let parse = |text: &str, millis: bool| {
        let text = text.trim();
        if let Ok(value) = text.parse::<f64>() {
            if !value.is_finite() || value <= 0.0 {
                return None;
            }
            let seconds = if millis { value / 1000.0 } else { value };
            return Some((seconds.ceil() as u64).max(1).min(cap));
        }
        if millis {
            return None;
        }
        let delay = httpdate::parse_http_date(text)
            .ok()?
            .duration_since(now)
            .ok()?;
        (!delay.is_zero())
            .then(|| (delay.as_secs() + u64::from(delay.subsec_nanos() != 0)).min(cap))
    };
    let names = ["retry-after", "retry-after-ms"];
    let seconds = names
        .iter()
        .find_map(|name| parse(headers.get(*name)?.to_str().ok()?, name.ends_with("-ms")))
        .or_else(|| {
            names.iter().find_map(|name| {
                [&body["error"], &body["response"]["error"]]
                    .into_iter()
                    .find_map(|error| {
                        let value = &error["headers"][*name];
                        match value {
                            Value::String(s) => parse(s, name.ends_with("-ms")),
                            Value::Number(n) => parse(&n.to_string(), name.ends_with("-ms")),
                            _ => None,
                        }
                    })
            })
        })?;
    Some(Box::new(HeaderValue::from(seconds)))
}

pub(super) fn clean(s: &str, account: &Account, key: &str) -> Option<String> {
    let text = crate::accounts::sanitize_provider_message(s.trim());
    (!text.is_empty() && !text.contains(key) && !account.echoes_credential(&text)).then_some(text)
}

pub(super) fn mapped_error(
    rule: &crate::settings::error_rules::Config,
    status: u16,
    message: &str,
    account: &Account,
    key: &str,
) -> Error {
    let code = if rule.passthrough_code {
        status
    } else {
        rule.response_code
            .and_then(|n| u16::try_from(n).ok())
            .filter(|n| (100..=999).contains(n))
            .unwrap_or(502)
    };
    let msg = if rule.passthrough_body {
        Some(message)
    } else {
        rule.custom_message.as_deref()
    };
    let msg = msg.and_then(|s| clean(s, account, key));
    let mut error = Error::new(
        code,
        "upstream_error",
        msg.as_deref().unwrap_or("Upstream request failed"),
    )
    .with_upstream_status(status);
    if let Some(provider) = error.4.as_mut() {
        provider.skip_monitoring = rule.skip_monitoring;
    }
    error
}

pub(super) fn content_refusal(
    status: u16,
    message: &str,
    account: &Account,
    key: &str,
) -> Rejection {
    let public = clean(message, account, key);
    Rejection {
        switch: false,
        same_account: 0,
        error: Error::new(
            status,
            "invalid_request_error",
            public
                .as_deref()
                .unwrap_or("Request blocked by upstream content policy"),
        )
        .with_upstream_status(status),
    }
}

pub(in crate::personal_keys::gateway) async fn image(
    g: &Gateway,
    resp: &reqwest::Response,
    raw: &[u8],
    complete: bool,
    account: &Account,
    key: &str,
) -> Result<Rejection> {
    if account.platform == "grok" {
        use crate::accounts::grok_quota::rejection::{Class, observe};
        let status = resp.status().as_u16();
        let observed = observe(
            &g.store,
            account,
            resp.headers(),
            status,
            raw,
            key,
            SystemTime::now().into(),
        )
        .await;
        let doc: Value = serde_json::from_slice(raw).unwrap_or_default();
        let public = crate::personal_keys::gateway::count::response::upstream_message(raw)
            .or_else(|| doc["error"].as_str().map(str::to_owned))
            .and_then(|s| clean(&s, account, key));
        if observed.class == Class::Content {
            return Ok(content_refusal(
                status,
                public.as_deref().unwrap_or_default(),
                account,
                key,
            ));
        }
        let message = public
            .clone()
            .unwrap_or_else(|| format!("xAI upstream returned status {status}"));
        let rules = crate::settings::error_rules::active(&g.store).await?;
        let rule = crate::settings::error_rules::matched(&rules, "grok", status, raw);
        let mut switch = false;
        let error = if let Some(rule) = rule {
            mapped_error(rule, status, &message, account, key)
        } else if !account.handles_error(status) {
            Error::new(500, "upstream_error", "Upstream gateway error")
        } else {
            switch = observed.class.switch(status);
            let kind = match status {
                400 => "invalid_request_error",
                404 => "not_found_error",
                429 => "rate_limit_error",
                _ => "upstream_error",
            };
            Error::new(status, kind, &message)
        };
        let mut error = error.with_upstream_status(status);
        if let Some(provider) = error.4.as_mut() {
            provider.skip_monitoring = rule.is_some_and(|r| r.skip_monitoring);
            provider.sample =
                public.map(|s| zeroize::Zeroizing::new(s.chars().take(600).collect()));
        }
        return Ok(Rejection {
            switch,
            same_account: if switch && !observed.cooled {
                account
                    .pool
                    .as_ref()
                    .and_then(|p| p.retries(status))
                    .unwrap_or(0)
            } else {
                0
            },
            error,
        });
    }
    classify(g, resp, raw, complete, account, key, Protocol::Images).await
}

pub(super) enum Protocol<'a> {
    Embeddings,
    AlphaSearch,
    Responses(Option<&'a crate::accounts::grok_quota::rejection::Rejection>),
    Images,
}
pub(super) async fn classify(
    g: &Gateway,
    resp: &reqwest::Response,
    raw: &[u8],
    complete: bool,
    account: &Account,
    key: &str,
    protocol: Protocol<'_>,
) -> Result<Rejection> {
    let grok = match protocol {
        Protocol::Responses(value) => value,
        Protocol::Images | Protocol::Embeddings | Protocol::AlphaSearch => None,
    };
    let status = resp.status().as_u16();
    // Match the bounded provider diagnostic. Bytes returned to the caller must be complete.
    let mut doc = serde_json::from_slice::<Value>(raw).ok();
    if let Some(value) = doc.as_mut() {
        crate::responses_sse::sanitize_failure(value);
    }
    // A provider may echo client input into metadata shown in the account editor.
    if let Some(error) = doc
        .as_mut()
        .and_then(|v| v.get_mut("error"))
        .and_then(Value::as_object_mut)
        && error
            .get("plan_type")
            .and_then(Value::as_str)
            .is_some_and(|s| s.contains(key))
    {
        error.remove("plan_type");
    }
    let json = doc.as_ref().unwrap_or(&Value::Null);
    let signals = Signals::new(raw, json);
    let message = if account.platform == "grok" && signals.message.is_empty() {
        json["error"].as_str().unwrap_or_default()
    } else {
        &signals.message
    };
    if grok.is_some_and(|r| r.class == crate::accounts::grok_quota::rejection::Class::Content) {
        return Ok(content_refusal(status, message, account, key));
    }
    let images = matches!(protocol, Protocol::Images);
    let clean = |s: &str| {
        if images && (s.contains(key) || account.echoes_credential(s)) {
            None
        } else {
            clean(s, account, key)
        }
    };
    let public = clean(message);
    let context = signals.context;
    let capacity = signals.capacity;
    let transient = status == 400 && signals.processing;
    let driver_rejected = images
        && account.oauth.is_some()
        && complete
        && crate::image_request::codex::driver_rejected(
            status,
            message,
            &crate::image_request::codex::main_model(),
        );
    let search = matches!(protocol, Protocol::AlphaSearch);
    // Tool entitlement is independent of model access. Spend only the normal
    // failover budget and do not record a health failure on this account.
    if search
        && status == 403
        && account.oauth.is_some()
        && complete
        && json["detail"].as_str().is_some_and(|s| {
            let text = s.trim();
            text.strip_suffix('.')
                .unwrap_or(text)
                .eq_ignore_ascii_case("Literature search is unavailable")
        })
    {
        return Ok(Rejection {
            switch: true,
            same_account: 0,
            error: provider_error(status).with_upstream_status(status),
        });
    }
    let missing_search_endpoint = search && account.oauth.is_none() && matches!(status, 404 | 405);
    let advice = crate::personal_keys::gateway::recovery::Advice::read(
        status,
        json,
        capacity,
        resp.headers(),
    );
    let switch = missing_search_endpoint
        || !driver_rejected
            && grok.map_or_else(
                || {
                    !context
                        && (advice.reason
                            == crate::personal_keys::gateway::recovery::Reason::Ineligible
                            || capacity
                            || transient
                            || matches!(status, 401 | 402 | 403 | 405 | 413 | 429 | 500..=599))
                },
                |r| r.class.switch(status),
            );
    let standalone = matches!(protocol, Protocol::Embeddings | Protocol::AlphaSearch);
    // Search returns ordinary provider errors to the caller as a completed forward.
    // Embeddings treats them as a failed forward. Capacity shedding belongs to the request.
    if standalone && account.platform == "openai" && !capacity {
        g.ws.transient
            .report(&g.store, &account.id, search && !switch, None)
            .await;
    }
    if images
        && account.platform == "openai"
        && !capacity
        && !crate::personal_keys::gateway::images::capacity(json)
        && (!switch || status >= 500)
    {
        g.ws.transient
            .report(&g.store, &account.id, status < 500, None)
            .await;
    }
    if standalone && !switch {
        // The standalone endpoints return ordinary validation failures to the caller
        // before applying any account health policy or failover rule.
        return Ok(Rejection {
            switch: false,
            same_account: 0,
            error: upstream().with_upstream_status(status),
        });
    }
    let rules = crate::settings::error_rules::active(&g.store).await?;
    let rule = crate::settings::error_rules::matched(&rules, account.platform, status, raw)
        .filter(|_| !switch || !raw.is_empty() && (status == 413 || !capacity));
    let rule = rule.filter(|_| !standalone || status != 413 && !capacity);
    let skipped = !switch && !account.handles_error(status);
    let disabled = if let Some(rejection) = grok {
        rejection.cooled
    } else if search && matches!(status, 401 | 404 | 405) {
        // A tool endpoint failure does not change the account’s model availability.
        false
    } else if !driver_rejected && !context && (switch || rule.is_none() && !skipped) {
        signals.observe(g, account, status, resp.headers()).await?
    } else {
        signals.record_activity(g, account);
        false
    };
    let switch = switch || grok.is_none() && disabled;
    let mut error = if let Some(rule) = rule {
        mapped_error(rule, status, message, account, key)
    } else if skipped {
        Error::new(500, "upstream_error", "Upstream gateway error")
    } else if switch && status == 413 {
        provider_error(status)
    } else if capacity && switch {
        Error::new(
            503,
            "server_error",
            [
                message,
                json["error"]["message"].as_str().unwrap_or(""),
                json["response"]["error"]["message"].as_str().unwrap_or(""),
                json["message"].as_str().unwrap_or(""),
            ]
            .into_iter()
            .filter(|s| capacity_message(&s.to_lowercase()))
            .find_map(clean)
            .as_deref()
            .unwrap_or("Upstream service is temporarily overloaded, please retry later"),
        )
    } else if context && status != 400 {
        Error::new(
            502,
            "upstream_error",
            public.as_deref().unwrap_or("Upstream request failed"),
        )
    } else if switch && status == 400 {
        upstream()
    } else {
        provider_error(status)
    }
    .with_upstream_status(status);
    let cap = g.store.8.retry_after_max_seconds;
    let now = SystemTime::now();
    error.3 = if switch
        && account.platform == "openai"
        && matches!(protocol, Protocol::Responses(_))
        && resp.headers().contains_key(header::RETRY_AFTER)
    {
        failover_retry_after(resp.headers(), cap, now)
    } else {
        checked_retry_after(status, capacity, resp.headers(), json, cap, now)
    };
    if let Some(provider) = error.4.as_mut() {
        if images && !raw.is_empty() && g.store.8.upstream_diagnostic_bytes() > 0 {
            let text = String::from_utf8_lossy(raw);
            let retained =
                text.floor_char_boundary(g.store.8.upstream_diagnostic_bytes().min(text.len()));
            provider.diagnostic = Some(
                if !complete || text.contains(key) || account.echoes_credential(&text) {
                    "[redacted]".into()
                } else {
                    crate::ops_log_redact::diagnostic(&text[..retained])
                },
            );
        }
        provider.sample = public
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| zeroize::Zeroizing::new(s.chars().take(600).collect()));
        provider.skip_monitoring = rule.is_some_and(|r| r.skip_monitoring);
    }
    let recovery = (rule.is_none()
        && !skipped
        && !switch
        && !capacity
        && complete
        && account.passthrough
        && account.platform == "openai"
        && matches!(protocol, Protocol::Responses(_)))
    .then(|| recovery_error(status, context, &json["error"]))
    .flatten();
    if let Some(payload) = recovery {
        error.0 = status;
        error.1 = "invalid_request_error";
        error.2 = payload["message"].as_str().unwrap_or_default().into();
        if let Some(provider) = error.4.as_mut() {
            provider.client_body = Some(
                json!({"error":payload})
                    .to_string()
                    .into_bytes()
                    .into_boxed_slice(),
            );
        }
    } else if rule.is_none() && !skipped && !switch && (images || status == 400 && complete) {
        let mut payload = if images {
            let kind = match status {
                400 => "invalid_request_error",
                401 => "authentication_error",
                403 => "permission_error",
                404 => "not_found_error",
                429 => "rate_limit_error",
                500..=599 => "api_error",
                _ => "upstream_error",
            };
            let fallback = format!("Upstream request failed (status {status})");
            error.0 = status;
            error.2 = public
                .as_deref()
                .filter(|_| complete)
                .unwrap_or(&fallback)
                .into();
            json!({"type":kind,"message":error.2})
        } else {
            json!({"type":"invalid_request_error","message":public.as_deref().unwrap_or("Upstream rejected the request")})
        };
        if complete {
            let nested = json["error"]["message"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok());
            for field in ["type", "code", "param"] {
                let value = json["error"][field]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        if field == "code" {
                            nested.as_ref()?["error"]["code"].as_str()
                        } else {
                            None
                        }
                    });
                if let Some(value) = value.and_then(clean) {
                    payload[field] = value.into();
                }
            }
        }
        if let Some(provider) = error.4.as_mut() {
            provider.client_body = Some(
                json!({"error":payload})
                    .to_string()
                    .into_bytes()
                    .into_boxed_slice(),
            );
        }
    }
    let same_account = if disabled || status == 413 {
        0
    } else if grok.is_some() {
        account
            .pool
            .as_ref()
            .and_then(|p| p.retries(status))
            .unwrap_or(0)
    } else if capacity {
        account.pool.as_ref().map_or(1, |p| p.limit().min(1))
    } else if standalone {
        // The standalone handler reselects immediately on other definitive failures,
        // even when the account pool has retries configured for this status.
        0
    } else if transient {
        account.pool.as_ref().map_or(0, |p| p.limit())
    } else {
        account
            .pool
            .as_ref()
            .and_then(|p| p.retries(status))
            .unwrap_or(0)
    };
    if account.platform == "openai" && complete {
        error.6 = advice;
    }
    Ok(Rejection {
        switch,
        error,
        same_account,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhausted_failover_filters_and_bounds_direct_retry_headers() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1800000000);
        let check = |raw: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::RETRY_AFTER, HeaderValue::from_str(raw).unwrap());
            failover_retry_after(&headers, Some(20), now).map(|v| v.to_str().unwrap().to_owned())
        };
        assert_eq!(check("5").as_deref(), Some("5"));
        assert_eq!(check("120").as_deref(), Some("20"));
        for text in ["", "not-a-delay", "-2", "604801", "2.5", "+1"] {
            assert_eq!(check(text), None);
        }
        let date = |n| httpdate::fmt_http_date(now + Duration::from_secs(n));
        assert_eq!(check(&date(10)), Some(date(10)));
        assert_eq!(check(&date(600)).as_deref(), Some("20"));
        assert_eq!(check(&date(604801)), None);
    }

    #[test]
    fn retry_after_only_for_limits_and_rounded_up_with_a_cap() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1800000000);
        let body = json!({"response":{"error":{"headers":{"retry-after-ms":1001}}}});
        let mut headers = HeaderMap::new();
        let check = |status, capacity, headers: &HeaderMap, cap| {
            checked_retry_after(status, capacity, headers, &body, cap, now)
                .map(|v| v.to_str().unwrap().to_owned())
        };
        assert_eq!(check(429, false, &headers, None).as_deref(), Some("2"));
        headers.insert("retry-after", HeaderValue::from_static("0.1"));
        assert_eq!(check(429, false, &headers, None).as_deref(), Some("1"));
        headers.insert(
            "retry-after",
            HeaderValue::from_str(&httpdate::fmt_http_date(now + Duration::from_secs(900)))
                .unwrap(),
        );
        assert_eq!(check(429, false, &headers, None).as_deref(), Some("300"));
        assert_eq!(check(429, false, &headers, Some(15)).as_deref(), Some("15"));
        assert_eq!(check(503, false, &headers, None), None);
        assert_eq!(check(429, true, &headers, None), None);
    }
}

#[test]
fn recovery_forwards_only_actionable_paths_without_provider_diagnostics() {
    let mut raw = json!({"code":"invalid_encrypted_content","param":"input[3].content[1].text","message":"do not copy"});
    let value = recovery_error(400, false, &raw).unwrap();
    assert_eq!(value["param"], raw["param"]);
    assert!(!value.to_string().contains("do not copy"));
    for path in [
        "input[3].private",
        "messages[3]\n",
        "host.example.test",
        &"input[2]".repeat(30),
    ] {
        raw["param"] = path.into();
        assert!(
            recovery_error(400, false, &raw)
                .unwrap()
                .get("param")
                .is_none()
        );
    }
    assert!(recovery_error(403, true, &raw).is_none());
    assert_eq!(
        recovery_error(413, true, &raw).unwrap()["code"],
        "context_length_exceeded"
    );
    raw["code"] = "context_too_large".into();
    assert_eq!(
        recovery_error(502, true, &raw).unwrap()["code"],
        "context_too_large"
    );
}
