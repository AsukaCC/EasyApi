//! Native Responses tool requests used by the standalone Grok search endpoints.
use super::super::{dispatch::Reply, *};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::personal_keys::gateway) enum Kind {
    Web,
    X,
}

impl Kind {
    pub(in crate::personal_keys::gateway) fn from_path(path: &str) -> Option<Self> {
        match path {
            "/v1/web_search" | "/web_search" => Some(Self::Web),
            "/v1/x_search" | "/x_search" => Some(Self::X),
            _ => None,
        }
    }
    pub(in crate::personal_keys::gateway) fn endpoint(self, bare: bool) -> &'static str {
        match (self, bare) {
            (Self::Web, true) => "/web_search",
            (Self::X, true) => "/x_search",
            (Self::Web, false) => "/v1/web_search",
            (Self::X, false) => "/v1/x_search",
        }
    }
    pub(in crate::personal_keys::gateway) fn model(self) -> &'static str {
        match self {
            Self::Web => "grok-web-search",
            Self::X => "grok-x-search",
        }
    }
    pub(in crate::personal_keys::gateway) fn require_group(self, platform: &str) -> Result<()> {
        if platform == "grok" {
            return Ok(());
        }
        if platform.is_empty() {
            return Err(Error::new(401, "authentication_error", "Invalid API key"));
        }
        Err(Error::new(
            404,
            "not_found_error",
            match self {
                Self::Web => "Web Search API is not supported for this platform",
                Self::X => "X Search API is not supported for this platform",
            },
        ))
    }
    pub(in crate::personal_keys::gateway::responses_ws::http) fn tool(self) -> &'static str {
        match self {
            Self::Web => "web_search",
            Self::X => "x_search",
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(in crate::personal_keys::gateway) struct Search {
    #[serde(skip)]
    pub(in crate::personal_keys::gateway) endpoint: &'static str,
    query: Option<String>,
    input: Option<String>,
    max_results: Option<i64>,
    allowed_x_handles: Option<Vec<String>>,
    excluded_x_handles: Option<Vec<String>>,
    from_date: Option<String>,
    to_date: Option<String>,
    enable_image_understanding: Option<bool>,
    enable_video_understanding: Option<bool>,
}

impl Search {
    pub(in crate::personal_keys::gateway) fn parse(
        body: &Value,
        endpoint: &'static str,
    ) -> Result<Self> {
        let mut search: Self =
            Self::deserialize(body).map_err(|_| invalid("Invalid search request"))?;
        if search.query().is_empty() {
            return Err(invalid("query is required"));
        }
        search.endpoint = endpoint;
        Ok(search)
    }
    pub(in crate::personal_keys::gateway) fn query(&self) -> &str {
        self.query
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .unwrap_or_else(|| self.input.as_deref().unwrap_or_default().trim())
    }
    fn limit(&self) -> usize {
        self.max_results.filter(|n| *n > 0).unwrap_or(5).min(20) as usize
    }
    pub(in crate::personal_keys::gateway) fn wire(&self, kind: Kind, model: &str) -> Value {
        let name = kind.tool();
        let (where_, title) = match kind {
            Kind::Web => ("the web", "page title"),
            Kind::X => ("X", "post or page title"),
        };
        let prompt = format!(
            r#"Search {where_} for the user query below. Return ONLY valid JSON with this exact shape: {{"results":[{{"url":"https://...","title":"{title}","snippet":"concise factual summary"}}]}}. Return at most {} unique results. Every URL must be an actual {name} source. Populate a non-empty title and snippet for every result. Do not wrap the JSON in markdown.

User query:
{}"#,
            self.limit(),
            self.query()
        );
        let mut tool = json!({"type":name});
        if kind == Kind::X {
            for (key, list) in [
                ("allowed_x_handles", &self.allowed_x_handles),
                ("excluded_x_handles", &self.excluded_x_handles),
            ] {
                if let Some(list) = list.as_ref().filter(|l| !l.is_empty()) {
                    tool[key] = json!(list);
                }
            }
            for (key, value) in [("from_date", &self.from_date), ("to_date", &self.to_date)] {
                if let Some(v) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                    tool[key] = json!(v);
                }
            }
            for (key, flag) in [
                (
                    "enable_image_understanding",
                    self.enable_image_understanding,
                ),
                (
                    "enable_video_understanding",
                    self.enable_video_understanding,
                ),
            ] {
                if let Some(flag) = flag {
                    tool[key] = json!(flag);
                }
            }
        }
        let mut wire = json!({"model":model,"input":prompt,"include":[format!("{name}_call.action.sources")],"tools":[tool],"store":false,"stream":false});
        if kind == Kind::X {
            wire["tool_choice"] = json!("required");
        }
        wire
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Source {
    url: String,
    title: String,
    snippet: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    page_age: String,
}
fn normalize(url: &str) -> Option<String> {
    let raw = url.trim().split('#').next()?;
    let (scheme, rest) = raw.split_once("://")?;
    let parsed = reqwest::Url::parse(raw).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
        return None;
    }
    let split = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, suffix) = rest.split_at(split);
    if authority.is_empty() || authority.contains('\\') {
        return None;
    }
    let (userinfo, host) = authority
        .rsplit_once('@')
        .map_or(("", authority), |(_, host)| {
            (&authority[..authority.len() - host.len()], host)
        });
    let slash = if suffix.starts_with('/') { "" } else { "/" };
    Some(format!(
        "{}://{userinfo}{}{slash}{suffix}",
        scheme.to_ascii_lowercase(),
        host.to_ascii_lowercase()
    ))
}
fn title(text: &str, url: &str) -> String {
    let text = text.trim();
    if text == url || text.parse::<i64>().is_ok() {
        String::new()
    } else {
        text.to_owned()
    }
}
fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn extract(body: &Value, limit: usize) -> Vec<Source> {
    let mut sources = HashMap::<String, Source>::new();
    let mut order = Vec::new();
    let mut texts = Vec::new();
    let mut add = |v: &Value, citation: bool| {
        let url = v["url"].as_str().unwrap_or_default().trim();
        let Some(key) = normalize(url) else { return };
        let source = sources.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            Source {
                url: url.to_owned(),
                ..Default::default()
            }
        });
        if source.title.is_empty() {
            source.title = title(v["title"].as_str().unwrap_or_default(), &source.url);
        }
        if !citation && source.snippet.is_empty() {
            source.snippet = v["snippet"].as_str().unwrap_or_default().trim().to_owned();
        }
    };
    for item in items(&body["output"]) {
        match item["type"].as_str() {
            Some("web_search_call" | "x_search_call") => {
                for src in items(&item["action"]["sources"]) {
                    add(src, false);
                }
            }
            Some("message") => {
                for part in items(&item["content"]).filter(|p| p["type"] == "output_text") {
                    for cite in items(&part["annotations"])
                        .filter(|v| matches!(v["type"].as_str(), Some("web" | "url_citation")))
                    {
                        add(cite, true);
                    }
                    if let Some(text) = part["text"].as_str() {
                        texts.push(text);
                    }
                }
            }
            _ => (),
        }
    }
    #[derive(Deserialize)]
    struct Structured {
        results: Vec<Source>,
    }
    let mut out = Vec::new();
    for text in texts {
        let Some((start, end)) = text.find('{').zip(text.rfind('}')) else {
            continue;
        };
        let Some(payload) = text
            .get(start..=end)
            .and_then(|s| serde_json::from_str::<Structured>(s).ok())
        else {
            continue;
        };
        for result in payload.results {
            let Some(mut source) = normalize(&result.url).and_then(|k| sources.remove(&k)) else {
                continue;
            };
            let new_title = title(&result.title, &source.url);
            if !new_title.is_empty() {
                source.title = new_title;
            }
            if !result.snippet.trim().is_empty() {
                source.snippet = result.snippet.trim().into();
            }
            source.page_age = result.page_age;
            out.push(source);
            if out.len() == limit {
                return out;
            }
        }
    }
    for mut source in order
        .into_iter()
        .filter_map(|k| sources.remove(&k))
        .take(limit - out.len())
    {
        if source.title.is_empty()
            && let Ok(parsed) = reqwest::Url::parse(&source.url)
        {
            let host = parsed.host_str().unwrap_or_default();
            let host = host.strip_prefix("www.").unwrap_or(host);
            source.title = parsed
                .port()
                .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
        }
        out.push(source);
    }
    out
}
pub(in crate::personal_keys::gateway::responses_ws::http) fn failure(
    status: u16,
    switch: bool,
) -> Reply {
    Reply::Rejected(rejection::Rejection {
        switch,
        same_account: 0,
        error: Error::new(502, "web_search_error", "web search failed")
            .with_upstream_status(status),
    })
}

pub(in crate::personal_keys::gateway::responses_ws::http) async fn finish(
    search: &Search,
    g: &Gateway,
    claim: &Claim,
    account: &super::super::super::Account,
    start: Instant,
    mut response: reqwest::Response,
    client_key: &str,
) -> Result<Reply> {
    let trace = account.forwarded_request_id(response.headers(), client_key);
    let bytes = match tokio::time::timeout(
        Duration::from_secs(120),
        response::read(
            &mut response,
            (4 << 20).min(g.store.8.response_read_limit()),
        ),
    )
    .await
    {
        Ok(Ok(bytes)) => bytes,
        _ => return Ok(failure(502, true)),
    };
    let results = serde_json::from_slice(&bytes)
        .ok()
        .map(|v| extract(&v, search.limit()))
        .filter(|r| !r.is_empty());
    let body = json!({"query":search.query(),"max_results":search.limit(),"provider":"grok-native","results":results});
    let meter = paid::chat_meter(Default::default(), &account.model, Default::default(), true);
    paid::persist(g, claim, meter, account, start, None, trace.as_deref()).await?;
    Ok(Reply::Accepted(Json(body).into_response()))
}
