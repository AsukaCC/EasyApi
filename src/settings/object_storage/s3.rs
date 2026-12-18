//! S3 SigV4 transport for admin probes and image task artifacts.
use super::{Kind, S3};
use aws_credential_types::Credentials;
use aws_sigv4::{
    http_request::{
        PayloadChecksumKind, PercentEncodingMode, SignableBody, SignableRequest, SignatureLocation,
        SigningInstructions, SigningSettings, UriPathNormalizationMode, sign,
    },
    sign::v4,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, header};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::{Client, Url};
use std::time::{Duration, SystemTime};

const KEY_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');
const PROBE: &[u8] = b"easysub2api-image-storage-check";

fn dns_bucket(name: &str) -> bool {
    (3..=63).contains(&name.len())
        && name.parse::<std::net::IpAddr>().is_err()
        && name.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

pub(super) fn address(cfg: &S3, region: &str, key: Option<&str>) -> Result<Url, String> {
    let invalid = || "invalid S3 endpoint or bucket".to_owned();
    if region.is_empty()
        || !region
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("invalid S3 region".into());
    }
    let mut url = if cfg.endpoint.is_empty() {
        Url::parse(&format!("https://s3.{region}.amazonaws.com"))
    } else {
        Url::parse(&cfg.endpoint)
    }
    .map_err(|_| invalid())?;
    let host = url.host_str().ok_or_else(invalid)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || matches!(cfg.bucket.as_str(), "." | "..")
        || cfg.bucket.contains('/')
    {
        return Err(invalid());
    }
    let mut path = url.path().trim_end_matches('/').to_owned();
    if !cfg.force_path_style
        && url.domain().is_some()
        && dns_bucket(&cfg.bucket)
        && !(url.scheme() == "https" && cfg.bucket.contains('.'))
    {
        let name = format!("{}.{host}", cfg.bucket);
        url.set_host(Some(&name)).map_err(|_| invalid())?;
    } else {
        path.push('/');
        path.push_str(&utf8_percent_encode(&cfg.bucket, KEY_SEGMENT).to_string());
    }
    if let Some(key) = key {
        for part in key.split('/') {
            if matches!(part, "." | "..") {
                return Err("invalid S3 object prefix".into());
            }
            path.push('/');
            path.push_str(&utf8_percent_encode(part, KEY_SEGMENT).to_string());
        }
    }
    url.set_path(&path);
    Ok(url)
}

fn signature(
    cfg: &S3,
    region: &str,
    url: &Url,
    method: &Method,
    mime: Option<&str>,
    expiry: Option<Duration>,
) -> Result<SigningInstructions, String> {
    let invalid = || "failed to sign S3 request".to_owned();
    if !cfg
        .access_key_id
        .bytes()
        .all(|b| b.is_ascii_graphic() && !b"/,=".contains(&b))
    {
        return Err(invalid());
    }
    let identity = Credentials::new(
        &cfg.access_key_id,
        &cfg.secret_access_key,
        None,
        None,
        "object storage",
    )
    .into();
    let mut settings = SigningSettings::default();
    settings.percent_encoding_mode = PercentEncodingMode::Single;
    settings.uri_path_normalization_mode = UriPathNormalizationMode::Disabled;
    settings.payload_checksum_kind = PayloadChecksumKind::XAmzSha256;
    if let Some(ttl) = expiry {
        settings.signature_location = SignatureLocation::QueryParams;
        settings.expires_in = Some(ttl);
    }
    let params = v4::SigningParams::builder()
        .identity(&identity)
        .region(region)
        .name("s3")
        .time(SystemTime::now())
        .settings(settings)
        .build()
        .map_err(|_| invalid())?
        .into();
    let content_type = mime.map(|v| ("content-type", v));
    let req = SignableRequest::new(
        method.as_str(),
        url.as_str(),
        content_type.into_iter(),
        SignableBody::UnsignedPayload,
    )
    .map_err(|_| invalid())?;
    let signature = tracing_core::dispatcher::with_default(&tracing_core::Dispatch::none(), || {
        sign(req, &params)
    })
    .map_err(|_| invalid())?;
    Ok(signature.into_parts().0)
}

pub(super) fn presigned(cfg: &S3, mut url: Url, expiry: Duration) -> Result<String, String> {
    let instructions = signature(cfg, &cfg.region, &url, &Method::GET, None, Some(expiry))?;
    let mut request = axum::http::Request::get(url.as_str())
        .body(())
        .map_err(|_| "invalid S3 URL")?;
    instructions.apply_to_request_http1x(&mut request);
    url.set_query(request.uri().query());
    Ok(url.to_string())
}

pub(super) fn signed(
    cfg: &S3,
    region: &str,
    url: &Url,
    method: &Method,
    mime: Option<&str>,
) -> Result<HeaderMap, String> {
    let invalid = || "failed to sign S3 request".to_owned();
    let instructions = signature(cfg, region, url, method, mime, None)?;
    let mut headers = HeaderMap::new();
    if let Some(mime) = mime {
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_str(mime).map_err(|_| invalid())?,
        );
    }
    for (name, value) in instructions.headers() {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
        let mut value = HeaderValue::from_str(value).map_err(|_| invalid())?;
        value.set_sensitive(name == header::AUTHORIZATION);
        headers.insert(name, value);
    }
    Ok(headers)
}

pub(super) async fn send(
    client: &Client,
    cfg: &S3,
    region: &str,
    url: &Url,
    method: Method,
    body: Option<(&str, axum::body::Bytes)>,
) -> Result<reqwest::Response, String> {
    let headers = signed(
        cfg,
        region,
        url,
        &method,
        body.as_ref().map(|(mime, _)| *mime),
    )?;
    let label = method.as_str().to_owned();
    let mut req = client.request(method, url.clone()).headers(headers);
    if let Some((_, body)) = body {
        req = req.body(body);
    }
    let response = req
        .send()
        .await
        .map_err(|_| format!("S3 {label} connection failed"))?;
    if !response.status().is_success() {
        return Err(format!(
            "S3 {label} returned HTTP {}",
            response.status().as_u16()
        ));
    }
    Ok(response)
}

async fn image_check(client: Client, cfg: S3, region: String, url: Url) -> Result<(), String> {
    // The caller may close the panel while reading the probe. Always attempt cleanup after PUT.
    send(
        &client,
        &cfg,
        &region,
        &url,
        Method::PUT,
        Some(("application/octet-stream", PROBE.into())),
    )
    .await?;
    let checked = async {
        let mut response = send(&client, &cfg, &region, &url, Method::GET, None).await?;
        let mut offset = 0;
        while let Some(chunk) = response.chunk().await.map_err(|_| "S3 GET read failed")? {
            if !PROBE[offset..].starts_with(&chunk) {
                return Err("S3 GetObject: connection check returned unexpected data".into());
            }
            offset += chunk.len();
        }
        if offset != PROBE.len() {
            return Err("S3 GetObject: connection check returned unexpected data".into());
        }
        Ok(())
    }
    .await;
    let _ = tokio::time::timeout(
        Duration::from_secs(5),
        send(&client, &cfg, &region, &url, Method::DELETE, None),
    )
    .await;
    checked
}

pub(super) async fn check(cfg: &S3, kind: Kind) -> Result<(), String> {
    if cfg.bucket.is_empty() || cfg.access_key_id.is_empty() || cfg.secret_access_key.is_empty() {
        return Err(match kind {
            Kind::Backup => {
                "incomplete S3 config: bucket, access_key_id, secret_access_key are required"
            }
            Kind::Image => {
                "image storage is enabled but bucket/access_key_id/secret_access_key are incomplete"
            }
        }
        .into());
    }
    let region = if cfg.region.is_empty() {
        "auto"
    } else {
        cfg.region.as_str()
    };
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "failed to create S3 client")?;
    if kind == Kind::Backup {
        let url = address(cfg, region, None)?;
        send(&client, cfg, region, &url, Method::HEAD, None).await?;
        return Ok(());
    }
    let prefix = cfg.prefix.trim_matches('/');
    let object = format!(".easysub2api-connection-check-{}", uuid::Uuid::new_v4());
    let key = if prefix.is_empty() {
        object
    } else {
        format!("{prefix}/{object}")
    };
    let url = address(cfg, region, Some(&key))?;
    tokio::spawn(image_check(client, cfg.clone(), region.to_owned(), url))
        .await
        .map_err(|_| "S3 connection check interrupted")?
}
