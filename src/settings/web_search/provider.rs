use super::repo::Candidate;
use crate::accounts::bounded_json;

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Item {
    url: String,
    title: String,
    description: String,
    content: String,
    age: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Items {
    results: Option<Vec<Item>>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Brave {
    web: Option<Items>,
}
#[derive(Serialize)]
pub(crate) struct Hit {
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) snippet: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) page_age: String,
}

#[derive(Debug)]
pub(super) enum Failure {
    Network,
    Provider,
    Http(u16),
}

pub(super) async fn search(p: &Candidate, query: &str) -> Result<Vec<Hit>, Failure> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(63));
    if let Some(proxy) = &p.proxy {
        builder = builder.proxy(proxy.clone());
    }
    let client = builder.build().map_err(|_| Failure::Provider)?;
    let url = match p.kind.as_str() {
        "brave" => "https://api.search.brave.com/res/v1/web/search",
        "tavily" => "https://api.tavily.com/search",
        _ => return Err(Failure::Provider),
    };
    execute(&client, p, query, url).await
}

async fn execute(
    client: &reqwest::Client,
    p: &Candidate,
    query: &str,
    url: &str,
) -> Result<Vec<Hit>, Failure> {
    let brave = p.kind == "brave";
    let req = if brave {
        client
            .get(url)
            .query(&[("q", query), ("count", "5")])
            .header("X-Subscription-Token", &p.api_key)
            .header("Accept", "application/json")
    } else {
        client
            .post(url)
            .bearer_auth(&p.api_key)
            .header("content-type", "application/json")
            .body(json!({"query":query,"max_results":5,"search_depth":"basic"}).to_string())
    };
    let response = req.send().await.map_err(|e| {
        if e.is_timeout() || e.is_connect() {
            Failure::Network
        } else {
            Failure::Provider
        }
    })?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(Failure::Http(response.status().as_u16()));
    }
    let body_error = |status: Option<u16>| {
        if status.is_none() {
            Failure::Network
        } else {
            Failure::Provider
        }
    };
    let items = if brave {
        bounded_json::<Brave>(response)
            .await
            .map_err(body_error)?
            .web
            .unwrap_or_default()
    } else {
        bounded_json::<Items>(response).await.map_err(body_error)?
    };
    Ok(items
        .results
        .unwrap_or_default()
        .into_iter()
        .map(|item| Hit {
            url: item.url,
            title: item.title,
            snippet: if brave {
                item.description
            } else {
                item.content
            },
            page_age: if brave { item.age } else { String::new() },
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        extract::Query,
        http::HeaderMap,
        routing::{get, post},
    };
    use std::collections::HashMap;

    #[tokio::test]
    async fn provider_requests_translate_into_the_same_search_result() {
        let secret = uuid::Uuid::now_v7().to_string();
        let brave_key = secret.clone();
        let tavily_key = secret.clone();
        let app=Router::new()
            .route("/brave",get(move |headers:HeaderMap,Query(q):Query<HashMap<String,String>>| async move {
                assert!(headers["x-subscription-token"].to_str().unwrap()==brave_key);
                assert_eq!(q["q"],"天气 & news");assert_eq!(q["count"],"5");
                Json(json!({"web":{"results":[{"url":"https://example.test/","title":"Example","description":"Text","age":"today"}]}}))
            }))
            .route("/tavily",post(move |headers:HeaderMap,Json(body):Json<serde_json::Value>|async move {
                assert!(headers["authorization"].to_str().unwrap()==format!("Bearer {tavily_key}"));
                assert!(body.get("api_key").is_none());
                assert_eq!(body["query"],"天气 & news");assert_eq!(body["max_results"],5);
                assert_eq!(body["search_depth"],"basic");
                Json(json!({"results":[{"url":"https://example.test/","title":"Example","content":"Text","score":0.9}]}))
            }));
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for kind in ["brave", "tavily"] {
            let p = Candidate {
                kind: kind.into(),
                api_key: secret.clone(),
                proxy: None,
                proxy_id: None,
                limit: 0,
                remaining: 0,
                subscribed_at: None,
            };
            let rows = execute(&client, &p, "天气 & news", &format!("http://{addr}/{kind}"))
                .await
                .unwrap();
            let public = serde_json::to_value(rows).unwrap();
            assert_eq!(public[0]["snippet"], "Text");
            assert_eq!(
                public[0]["page_age"].as_str(),
                (kind == "brave").then_some("today")
            );
        }
        server.abort();
    }
}
