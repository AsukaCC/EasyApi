use super::dto::Proxy;
use reqwest::{Client, ClientBuilder, Response, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    net::IpAddr,
    time::{Duration, Instant},
};

const DEADLINE: Duration = Duration::from_secs(10);
const LIMIT: usize = 1024 * 1024;
const TARGETS: [&str; 2] = [
    "http://ip-api.com/json/?lang=zh-CN",
    "http://api64.ipify.org?format=json",
];

pub(super) fn client_builder(row: &Proxy) -> Option<ClientBuilder> {
    let url = proxy_url(row)?;
    Some(
        Client::builder()
            .no_proxy()
            .proxy(reqwest::Proxy::all(url).ok()?)
            .redirect(reqwest::redirect::Policy::none()),
    )
}

pub(super) fn proxy_url(row: &Proxy) -> Option<Url> {
    // Build the URL from individual fields. A host cannot inject credentials, a path or a new port.
    // The upstream parser promotes both SOCKS labels to remote DNS at dial time.
    let scheme = match row.protocol.to_ascii_lowercase().as_str() {
        "http" => "http",
        "https" => "https",
        "socks5" | "socks5h" => "socks5h",
        _ => return None,
    };
    let mut url = Url::parse(&format!("{scheme}://example.invalid")).ok()?;
    if let Ok(ip) = row.host.parse::<IpAddr>() {
        url.set_ip_host(ip).ok()?;
    } else {
        if row.host.contains([':', '/', '?', '#', '@', '\\', '%'])
            || row.host.chars().any(char::is_whitespace)
        {
            return None;
        }
        url.set_host(Some(&row.host)).ok()?;
    }
    url.set_port(Some(u16::try_from(row.port).ok()?)).ok()?;
    if !row.username.is_empty() && !row.password.is_empty() {
        url.set_username(&row.username.replace('%', "%25")).ok()?;
        url.set_password(Some(&row.password.replace('%', "%25")))
            .ok()?;
    }
    Some(url)
}

pub(crate) fn public_destination(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => {
            !(v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || v.is_multicast()
                || v.is_unspecified())
        }
        IpAddr::V6(v) => {
            !(v.is_loopback()
                || v.is_unique_local()
                || v.is_unicast_link_local()
                || v.is_multicast()
                || v.is_unspecified())
        }
    }
}

#[derive(Default, Serialize)]
pub(super) struct Location {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(super) ip_address: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    city: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    region: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(super) country: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(super) country_code: String,
}

pub(super) struct Measurement {
    pub(super) ms: Option<u64>,
    pub(super) location: Location,
    pub(super) timezone: String,
    pub(super) message: String,
}
impl Measurement {
    fn success(ms: u64, location: Location, timezone: String) -> Self {
        Self {
            ms: Some(ms),
            location,
            timezone,
            message: "Proxy is accessible".into(),
        }
    }
    fn failure(message: String) -> Self {
        Self {
            ms: None,
            location: Location::default(),
            timezone: String::new(),
            message,
        }
    }
    pub(super) fn reply(&self) -> Value {
        let mut fields = json!(self.location);
        fields["success"] = self.ms.is_some().into();
        fields["message"] = json!(self.message);
        if let Some(ms) = self.ms.filter(|&n| n != 0) {
            fields["latency_ms"] = ms.into();
        }
        if !self.timezone.is_empty() {
            fields["timezone"] = json!(self.timezone);
        }
        fields
    }
    pub(super) fn observation(&self) -> Value {
        let mut fields = json!(self.location);
        fields["latency_status"] = if self.ms.is_some() {
            "success"
        } else {
            "failed"
        }
        .into();
        fields["latency_message"] = json!(self.message);
        if let Some(ms) = self.ms {
            fields["latency_ms"] = ms.into();
        }
        fields
    }
}

pub(super) enum Failure {
    Connection,
    Redirect,
    Status(u16),
    TooLarge,
    InvalidResponse,
    MissingIp,
    TimedOut,
}
impl Failure {
    // Never copy a response body, URL, credentials or an upstream-controlled error into the UI.
    fn message(self) -> String {
        let detail = match self {
            Self::Connection => "proxy connection failed".into(),
            Self::Redirect => "invalid redirect".into(),
            Self::Status(code) => format!("request failed with status: {code}"),
            Self::TooLarge => format!("proxy probe response exceeds limit: {LIMIT}"),
            Self::InvalidResponse => "invalid probe response".into(),
            Self::MissingIp => "ipify: no IP found in response".into(),
            Self::TimedOut => "proxy connection timed out".into(),
        };
        format!("all probe URLs failed, last error: {detail}")
    }
}

pub(super) async fn get(client: &Client, target: &str) -> Result<Response, Failure> {
    let mut url = Url::parse(target).map_err(|_| Failure::Connection)?;
    for _ in 0..10 {
        let address = (
            url.host_str().ok_or(Failure::Connection)?.to_owned(),
            url.port_or_known_default().ok_or(Failure::Connection)?,
        );
        let mut ips = tokio::net::lookup_host(address)
            .await
            .map_err(|_| Failure::Connection)?
            .peekable();
        if ips.peek().is_none() || !ips.all(|a| public_destination(a.ip())) {
            return Err(Failure::Connection);
        }
        let reply = client
            .get(url.clone())
            .send()
            .await
            .map_err(|_| Failure::Connection)?;
        if matches!(reply.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            let location = reply
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(Failure::Redirect)?;
            url = url.join(location).map_err(|_| Failure::Redirect)?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err(Failure::Redirect);
            }
            continue;
        }
        return Ok(reply);
    }
    Err(Failure::Redirect)
}

async fn query(client: &Client, target: &str, geo: bool) -> Result<Measurement, Failure> {
    let start = Instant::now();
    let mut reply = get(client, target).await?;
    let ms = start.elapsed().as_millis() as u64;
    if reply.status() != reqwest::StatusCode::OK {
        return Err(Failure::Status(reply.status().as_u16()));
    }
    if reply
        .content_length()
        .is_some_and(|size| size > LIMIT as u64)
    {
        return Err(Failure::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|_| Failure::Connection)? {
        if chunk.len() > LIMIT - body.len() {
            return Err(Failure::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    parse(&body, ms, geo)
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Geo {
    status: Option<String>,
    query: Option<String>,
    timezone: Option<String>,
    city: Option<String>,
    region: Option<String>,
    region_name: Option<String>,
    country: Option<String>,
    country_code: Option<String>,
}

fn parse(bytes: &[u8], ms: u64, geo: bool) -> Result<Measurement, Failure> {
    if !geo {
        #[derive(Deserialize)]
        struct Ip {
            ip: Option<String>,
        }
        let v: Ip = serde_json::from_slice(bytes).map_err(|_| Failure::InvalidResponse)?;
        let ip_address = v.ip.filter(|s| !s.is_empty()).ok_or(Failure::MissingIp)?;
        return Ok(Measurement::success(
            ms,
            Location {
                ip_address,
                ..Default::default()
            },
            String::new(),
        ));
    }
    let v: Geo = serde_json::from_slice(bytes).map_err(|_| Failure::InvalidResponse)?;
    if !v
        .status
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("success"))
    {
        return Err(Failure::InvalidResponse);
    }
    let location = Location {
        ip_address: v.query.unwrap_or_default(),
        region: v
            .region_name
            .filter(|s| !s.is_empty())
            .or(v.region)
            .unwrap_or_default(),
        city: v.city.unwrap_or_default(),
        country: v.country.unwrap_or_default(),
        country_code: v.country_code.unwrap_or_default(),
    };
    Ok(Measurement::success(
        ms,
        location,
        v.timezone.unwrap_or_default(),
    ))
}

pub(super) async fn measure(row: &Proxy) -> Measurement {
    let Some(client) = client_builder(row).and_then(|b| b.timeout(DEADLINE).build().ok()) else {
        return Measurement::failure("failed to create proxy client".into());
    };
    let mut last = Failure::Connection;
    for (index, url) in TARGETS.iter().enumerate() {
        match tokio::time::timeout(DEADLINE, query(&client, url, index == 0)).await {
            Ok(Ok(measurement)) => return measurement,
            Ok(Err(err)) => last = err,
            Err(_) => last = Failure::TimedOut,
        }
    }
    Measurement::failure(last.message())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_ms_and_timezone_follow_the_two_go_dtos() {
        let result=parse(br#"{"status":"SUCCESS","query":null,"regionName":null,"region":"RG","timezone":"Etc/UTC"}"#,0,true).ok().unwrap();
        assert_eq!(
            result.reply(),
            json!({"success":true,"message":"Proxy is accessible","region":"RG","timezone":"Etc/UTC"})
        );
        assert_eq!(
            result.observation(),
            json!({"latency_status":"success","latency_message":"Proxy is accessible","latency_ms":0,"region":"RG"})
        );
    }
}
