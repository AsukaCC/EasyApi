use crate::auth::Admin;
use axum::Json;
use reqwest::Client;
use serde::Serialize;
use serde_json::Value;
use std::{net::IpAddr, time::Duration};

#[derive(Serialize)]
struct Location {
    country: String,
    region: String,
    city: String,
    timezone: String,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Detection {
    Detected { location: Location },
    Conflict,
    Failed,
}

async fn get(client: &Client, url: &str, limit: usize) -> Option<Vec<u8>> {
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > limit - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

async fn lookup(client: &Client, endpoint: &str) -> Option<Location> {
    let bytes = get(client, endpoint, 128).await?;
    let ip: IpAddr = std::str::from_utf8(&bytes).ok()?.trim().parse().ok()?;
    if !crate::proxies::public_destination(ip) {
        return None;
    }
    let url =
        format!("https://ipwho.is/{ip}?fields=ip,success,country_code,region,city,timezone.id");
    let result: Value = serde_json::from_slice(&get(client, &url, 16384).await?).ok()?;
    let country = result["country_code"].as_str()?.trim().to_ascii_uppercase();
    let zone = result["timezone"]["id"]
        .as_str()?
        .parse::<chrono_tz::Tz>()
        .ok()?;
    if result["success"] != true
        || result["ip"].as_str()?.parse::<IpAddr>().ok()? != ip
        || !super::country(&country)
    {
        return None;
    }
    let region = result["region"].as_str().unwrap_or_default().trim();
    let city = result["city"].as_str().unwrap_or_default().trim();
    if region.len() > 128 || city.len() > 128 {
        return None;
    }
    Some(Location {
        country,
        region: region.into(),
        city: city.into(),
        timezone: zone.to_string(),
    })
}

pub(in crate::settings) async fn detect(_: Admin) -> Json<Value> {
    let Ok(client) = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
    else {
        return crate::settings::ok(Detection::Failed);
    };
    let results = tokio::join!(
        lookup(&client, "https://ipv4.icanhazip.com/"),
        lookup(&client, "https://ipv6.icanhazip.com/"),
    );
    crate::settings::ok(match results {
        (Some(v4), Some(v6)) if v4.timezone != v6.timezone => Detection::Conflict,
        (Some(location), _) | (_, Some(location)) => Detection::Detected { location },
        _ => Detection::Failed,
    })
}
