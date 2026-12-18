use super::{
    AdminCredential, Bytes, BytesRejection, Fault, Response, State, Store, audited,
    config::{DraftEndpoint, Endpoint, MODEL, normalize_url},
    failure, invalid, object, repo, writer,
};
use crate::proxies;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::{Duration, Instant};

#[derive(Clone, Serialize)]
pub(crate) struct Probe {
    ok: bool,
    status: &'static str,
    #[serde(skip_serializing_if = "str::is_empty")]
    error_code: &'static str,
    message: &'static str,
    latency_ms: u64,
    http_status: u16,
    retryable: bool,
    checked_at: String,
    token_applied: bool,
}

impl Probe {
    fn failed(code: &'static str, msg: &'static str, http: u16, retryable: bool) -> Self {
        Self {
            ok: false,
            status: "failed",
            error_code: code,
            message: msg,
            http_status: http,
            retryable,
            checked_at: String::new(),
            latency_ms: 0,
            token_applied: false,
        }
    }
    fn healthy(msg: &'static str, http: u16) -> Self {
        Self {
            ok: true,
            status: "healthy",
            ..Self::failed("", msg, http, false)
        }
    }
}

pub(super) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, Fault> {
    #[derive(Deserialize)]
    struct Request {
        #[serde(default)]
        endpoint: DraftEndpoint,
    }
    let mut tx = store.0.begin().await?;
    if let Err(res) = writer(&mut tx, &actor).await {
        return Ok(res);
    }
    let Some(req) =
        object(&proxies::body_bytes(body)?).and_then(|v| serde_json::from_value::<Request>(v).ok())
    else {
        return Ok(failure(
            invalid("prompt_audit_invalid_probe_request", "审计节点探测请求无效"),
            json!({}),
        ));
    };
    if req.endpoint.fields.id.is_empty()
        || req.endpoint.fields.name.is_empty()
        || req.endpoint.fields.base_url.is_empty()
    {
        return Ok(failure(
            invalid("prompt_audit_invalid_probe_request", "审计节点探测请求无效"),
            json!({}),
        ));
    }
    let start = Instant::now();
    let mut ep = req.endpoint.fields;
    let input_id = ep.id.clone();
    let mut token = zeroize::Zeroizing::new(req.endpoint.token.trim().to_owned());
    let url = normalize_url(&ep.base_url);
    if ep.timeout_ms == 0 {
        ep.timeout_ms = 3000;
    }
    if ep.input_limit == 0 {
        ep.input_limit = 4000;
    }
    ep.model = ep.model.trim().to_owned();
    if ep.model.is_empty() {
        ep.model = MODEL.into();
    }
    let valid = url.is_ok() && ep.bounds().is_ok();
    if let Ok(url) = url {
        ep.base_url = url;
        if valid && token.is_empty() {
            let config = repo::load(&mut tx).await?;
            if let Some(saved) = config
                .endpoints
                .iter()
                .find(|s| s.fields.id == ep.id.trim() && s.fields.base_url == ep.base_url)
            {
                token = saved.token(&store).unwrap_or_default();
            }
        }
    }
    tx.commit().await?;
    let mut result = if valid {
        contact(&ep, &token).await
    } else {
        Probe::failed("endpoint_invalid", "审计节点配置无效", 0, false)
    };
    result.token_applied = valid && !token.is_empty();
    result.checked_at = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
    result.latency_ms = start.elapsed().as_millis() as u64;
    let id = ep.id.trim();
    let id = if !valid {
        input_id.as_str()
    } else if id.is_empty() {
        "probe"
    } else {
        id
    };
    store
        .18
        .probes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.into(), result.clone());
    let extra = json!({"guard_endpoint_id":crate::monitor_sample(&input_id),"http_status":result.http_status,"latency_ms":result.latency_ms,"token_applied":result.token_applied,"retryable":result.retryable});
    Ok(audited(
        proxies::success(json!(&result)),
        extra,
        result.ok,
        (!result.ok).then_some(result.error_code),
    ))
}

use super::scanner::{self, ReadError, auth, bounded};
async fn contact(ep: &Endpoint, token: &str) -> Probe {
    let client = match reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_millis(ep.timeout_ms as u64))
        .build()
    {
        Ok(c) => c,
        Err(_) => return Probe::failed("endpoint_unsafe", "审计节点地址不在允许范围", 0, false),
    };
    let result = auth(client.get(format!("{}/v1/models", ep.base_url)), token)
        .send()
        .await;
    let response = match result {
        Ok(v) => v,
        Err(e) => {
            return Probe::failed(
                if e.is_timeout() {
                    "timeout"
                } else {
                    "connection_failed"
                },
                "无法连接审计节点",
                0,
                true,
            );
        }
    };
    let status = response.status();
    let http = status.as_u16();
    let bytes = match bounded(response).await {
        Ok(v) => v,
        Err(ReadError::Transport(_)) => {
            return Probe::failed("response_read_failed", "审计节点响应读取失败", http, true);
        }
        Err(ReadError::TooLarge) => {
            return Probe::failed("response_too_large", "审计节点响应无效", http, false);
        }
    };
    #[derive(Deserialize)]
    struct Models {
        data: Vec<Model>,
    }
    #[derive(Deserialize)]
    struct Model {
        #[serde(default)]
        id: String,
    }
    if status.is_success()
        && serde_json::from_slice::<Models>(&bytes)
            .is_ok_and(|m| m.data.iter().any(|item| item.id.trim() == ep.model))
    {
        return Probe::healthy("审计节点连接正常", http);
    }
    if !status.is_success() && !matches!(http, 404 | 405) {
        return Probe::failed(
            if matches!(http, 401 | 403) {
                "authentication_failed"
            } else {
                "probe_http_error"
            },
            "审计节点探测失败",
            http,
            http == 429 || status.is_server_error(),
        );
    }
    match scanner::scan(
        &client,
        ep,
        token,
        "Hello",
        &super::config::SCANNERS.map(str::to_owned),
    )
    .await
    {
        Ok(_) => Probe::healthy("审计节点模型调用正常", 200),
        Err(e) => Probe::failed(e.code, "审计节点模型调用失败", e.http, e.retryable),
    }
}
