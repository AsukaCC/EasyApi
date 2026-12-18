use super::{
    dto::Proxy,
    probe::{self, Measurement},
};
use reqwest::{
    Client,
    header::{ACCEPT, HeaderMap, HeaderValue},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{sync::LazyLock, time::Duration};
use tokio::time::{Instant, timeout, timeout_at};

struct Target {
    name: &'static str,
    url: &'static str,
    allowed: &'static [u16],
}
const TARGETS: &[Target] = &[
    Target {
        name: "openai",
        url: "https://api.openai.com/v1/models",
        allowed: &[401],
    },
    Target {
        name: "anthropic",
        url: "https://api.anthropic.com/v1/messages",
        allowed: &[400, 401, 404, 405],
    },
    Target {
        name: "grok",
        url: "https://api.x.ai/v1/models",
        allowed: &[401],
    },
];
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(15);
const BODY_LIMIT: usize = 8192;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36";

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Pass,
    Warn,
    Fail,
    Challenge,
}

#[derive(Serialize)]
struct Item {
    target: &'static str,
    status: Status,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    http_status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latency_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cf_ray: Option<String>,
}
impl Item {
    fn new(target: &'static str, status: Status, message: impl Into<String>) -> Self {
        Self {
            target,
            status,
            message: message.into(),
            http_status: None,
            latency_ms: None,
            cf_ray: None,
        }
    }
}

#[derive(Serialize)]
pub(super) struct Report<'a> {
    proxy_id: &'a str,
    checked_at: i64,
    score: i32,
    grade: &'static str,
    summary: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    exit_ip: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    country: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    country_code: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    base_latency_ms: Option<u64>,
    passed_count: i32,
    warn_count: i32,
    failed_count: i32,
    challenge_count: i32,
    items: Vec<Item>,
}
impl Report<'_> {
    pub(super) fn observation(&self, base: &Measurement) -> Value {
        let mut fields = base.observation();
        if self.base_latency_ms.is_none() {
            fields
                .as_object_mut()
                .expect("measurement object")
                .remove("latency_ms");
        }
        let status = if self.challenge_count > 0 {
            "challenge"
        } else if self.failed_count > 0 {
            "failed"
        } else if self.warn_count > 0 {
            "warn"
        } else {
            "healthy"
        };
        fields["quality_status"] = json!(status);
        fields["quality_score"] = json!(self.score);
        fields["quality_grade"] = json!(self.grade);
        fields["quality_checked"] = json!(self.checked_at);
        fields["quality_summary"] = json!(self.summary);
        fields["latency_message"] = json!(self.summary);
        if let Some(ray) = self.items.iter().find_map(|item| item.cf_ray.as_ref()) {
            fields["quality_cf_ray"] = json!(ray);
        }
        fields
    }
}

pub(super) async fn check<'a>(
    id: &'a str,
    checked_at: i64,
    row: &Proxy,
    base: &'a Measurement,
) -> Report<'a> {
    let mut items = Vec::with_capacity(4);
    if let Some(ms) = base.ms {
        let mut first = Item::new("base_connectivity", Status::Pass, "代理出口连通正常");
        first.latency_ms = Some(ms).filter(|&n| n > 0);
        items.push(first);
        if let Some(client) = client(row).await {
            for target in TARGETS {
                items.push(run(&client, target).await);
            }
        } else {
            items.push(Item::new("http_client", Status::Fail, "创建检测客户端失败"));
        }
    } else {
        items.push(Item::new("base_connectivity", Status::Fail, &base.message));
    }
    let count = |status| items.iter().filter(|i| i.status == status).count() as i32;
    let (passed, warn, failed, challenge) = (
        count(Status::Pass),
        count(Status::Warn),
        count(Status::Fail),
        count(Status::Challenge),
    );
    let score = (100 - warn * 10 - failed * 22 - challenge * 30).max(0);
    let grade = match score {
        90.. => "A",
        75.. => "B",
        60.. => "C",
        40.. => "D",
        _ => "F",
    };
    Report {
        proxy_id: id,
        checked_at,
        score,
        grade,
        summary: format!("通过 {passed} 项，告警 {warn} 项，失败 {failed} 项，挑战 {challenge} 项"),
        exit_ip: &base.location.ip_address,
        country: &base.location.country,
        country_code: &base.location.country_code,
        base_latency_ms: base.ms.filter(|&ms| ms > 0),
        passed_count: passed,
        warn_count: warn,
        failed_count: failed,
        challenge_count: challenge,
        items,
    }
}

async fn client(row: &Proxy) -> Option<Client> {
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json,text/html,*/*"),
    );
    let mut builder = probe::client_builder(row)?
        .user_agent(USER_AGENT)
        .default_headers(headers)
        .timeout(TOTAL_TIMEOUT);
    // Go's system trust store honors SSL_CERT_FILE on Linux. This path belongs to the
    // deployment environment, never to the probe request or imported proxy.
    if let Some(file) = std::env::var_os("SSL_CERT_FILE").filter(|p| !p.is_empty()) {
        let bytes = tokio::fs::read(file).await.ok()?;
        for cert in reqwest::Certificate::from_pem_bundle(&bytes).ok()? {
            builder = builder.add_root_certificate(cert);
        }
    }
    builder.build().ok()
}

async fn run(client: &Client, target: &Target) -> Item {
    let start = Instant::now();
    let mut item = Item::new(target.name, Status::Fail, "请求失败: 代理连接失败");
    let response = timeout(HEADER_TIMEOUT, probe::get(client, target.url)).await;
    item.latency_ms = Some(start.elapsed().as_millis() as u64).filter(|&ms| ms > 0);
    let mut response = match response {
        Ok(Ok(response)) => response,
        Ok(Err(_)) => return item,
        Err(_) => {
            item.message = "请求失败: 等待响应头超时".into();
            return item;
        }
    };
    let code = response.status().as_u16();
    item.http_status = Some(code);
    let read = async {
        let mut bytes = Vec::new();
        while bytes.len() <= BODY_LIMIT {
            let Some(chunk) = response.chunk().await? else {
                break;
            };
            bytes.extend_from_slice(&chunk[..chunk.len().min(BODY_LIMIT + 1 - bytes.len())]);
        }
        bytes.truncate(BODY_LIMIT);
        Ok::<_, reqwest::Error>(bytes)
    };
    let Ok(Ok(bytes)) = timeout_at(start + TOTAL_TIMEOUT, read).await else {
        item.message = "读取响应失败".into();
        return item;
    };
    classify(target, code, response.headers(), &bytes, &mut item);
    item
}

fn classify(target: &Target, code: u16, headers: &HeaderMap, body: &[u8], item: &mut Item) {
    if matches!(code, 403 | 429) && challenge(headers, body) {
        item.status = Status::Challenge;
        item.message = "命中 Cloudflare challenge".into();
        item.cf_ray = ray_id(headers, body);
    } else if target.allowed.contains(&code) {
        item.status = Status::Pass;
        item.message = if (200..300).contains(&code) {
            format!("HTTP {code}")
        } else {
            format!("HTTP {code}（目标可达）")
        };
    } else if code == 429 {
        item.status = Status::Warn;
        item.message = "目标返回 429，可能存在频控".into();
    } else {
        item.status = Status::Fail;
        item.message = format!("非预期状态码: {code}");
    }
}
fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
}
fn challenge(headers: &HeaderMap, body: &[u8]) -> bool {
    if header(headers, "cf-mitigated").eq_ignore_ascii_case("challenge") {
        return true;
    }
    let preview = body.trim_ascii();
    let text = String::from_utf8_lossy(&preview[..preview.len().min(4096)]).to_ascii_lowercase();
    [
        "window._cf_chl_opt",
        "just a moment",
        "enable javascript and cookies to continue",
        "__cf_chl_",
        "challenge-platform",
    ]
    .iter()
    .any(|marker| text.contains(marker))
        || (header(headers, "content-type")
            .to_ascii_lowercase()
            .contains("text/html")
            && (text.contains("<html") || text.contains("<!doctype html"))
            && (text.contains("cloudflare") || text.contains("challenge")))
}
fn ray_id(headers: &HeaderMap, body: &[u8]) -> Option<String> {
    static RAY: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)cf-ray[:\s=]+([a-z0-9-]+)").unwrap());
    static JS_RAY: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)cRay:\s*'([a-z0-9-]+)'").unwrap());
    let value = header(headers, "cf-ray");
    let text = String::from_utf8_lossy(body);
    let value = if value.is_empty() {
        RAY.captures(&text)
            .or_else(|| JS_RAY.captures(&text))?
            .get(1)?
            .as_str()
    } else {
        value
    };
    (value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    .then(|| value.to_owned())
}
