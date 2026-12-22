//! Direct Codex searches return an opaque document. PATs use the hosted Responses tool.
use super::super::{Account, Session};
use super::{
    dispatch::{Call, Reply},
    *,
};
use std::collections::HashSet;

pub(super) fn search_session(g: &Gateway, headers: &HeaderMap, body: &str) -> Option<Session> {
    let fallback = gjson::get(body, "id");
    Session::from_seed(
        g,
        encrypted::explicit_header(headers).unwrap_or_else(|| fallback.str()),
    )
}

pub(in crate::personal_keys::gateway::responses_ws) fn require_openai(
    platform: &str,
) -> Result<()> {
    if platform == "openai" {
        return Ok(());
    }
    if platform.is_empty() {
        return Err(Error::new(401, "authentication_error", "Invalid API key"));
    }
    Err(Error::new(
        404,
        "not_found_error",
        "Codex alpha search is only available for OpenAI groups",
    ))
}
pub(super) fn hosted(account: &Account) -> bool {
    account.oauth.is_some() && account.destination.url.path() == "/backend-api/codex/responses"
}

pub(super) fn wire(source: &Map<String, Value>, model: &str, hosted: bool) -> Result<Vec<u8>> {
    if !hosted {
        let mapped = Value::String(model.to_owned());
        let mut body: std::collections::BTreeMap<&str, &Value> =
            source.iter().map(|(k, v)| (k.as_str(), v)).collect();
        body.insert("model", &mapped);
        body.remove("prompt_cache_key");
        body.remove("prompt_cache_retention");
        return Ok(serde_json::to_vec(&body)?);
    }
    let mut prompt = String::from(
        "Execute this Codex standalone web.run request for another model.\nUse the hosted web_search tool when web/current information is needed.\nReturn concise source-backed results. Include titles, URLs, dates, and direct answers when available.\n",
    );
    for (key, heading, limit) in [
        ("commands", "\nCommands JSON:\n", 12000),
        ("settings", "\n\nSearch settings JSON:\n", 4000),
        ("input", "\n\nRecent conversation/input JSON:\n", 8000),
    ] {
        if let Some(value) = source.get(key) {
            prompt.push_str(heading);
            let text = serde_json::to_string(value)?;
            prompt.push_str(&text[..text.floor_char_boundary(limit.min(text.len()))]);
            if text.len() > limit {
                prompt.push_str("\n...<truncated>");
            }
        }
    }
    let mut tool = json!({"type":"web_search"});
    if let Some(settings) = source.get("settings") {
        if let Some(size) = settings["search_context_size"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            tool["search_context_size"] = size.into();
        }
        if settings["user_location"]
            .as_object()
            .is_some_and(|m| !m.is_empty())
        {
            tool["user_location"] = settings["user_location"].clone();
        }
    }
    Ok(serde_json::to_vec(
        &json!({"model":model,"store":false,"stream":true,
        "tools":[tool],"input":[{"role":"user","content":[{"type":"input_text","text":prompt}]}]}),
    )?)
}

pub(super) fn headers(call: &Call, account: &Account, force_cli: bool) -> HeaderMap {
    let hosted = hosted(account);
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    headers.insert(
        header::ACCEPT,
        if hosted {
            "text/event-stream"
        } else {
            "application/json"
        }
        .parse()
        .unwrap(),
    );
    const UA: &str = "codex_exec/0.157.1 (Windows 10.0.26200; x86_64) dumb (codex_exec; 0.157.1)";
    if account.oauth.is_some() {
        for (name, default) in [
            ("version", "0.157.1"),
            ("originator", "codex_exec"),
            ("user-agent", UA),
        ] {
            headers.insert(
                name,
                call.headers
                    .get(name)
                    .filter(|v| !v.is_empty())
                    .cloned()
                    .unwrap_or_else(|| header::HeaderValue::from_static(default)),
            );
        }
        if let Some(v) = call.headers.get("x-codex-turn-metadata") {
            headers.insert("x-codex-turn-metadata", v.clone());
        }
        if hosted
            && let Some(scope) = &account.messages_namespace
            && let Some(id) = call
                .original
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
        {
            let session = chat_bridge::cache::session_header(&format!(
                "sub2api:codex-account-identity:v1:account:{scope}:kind:session:value:{id}"
            ));
            headers.insert("session_id", session.clone());
            headers.insert("conversation_id", session);
        }
    }
    headers.extend(account.overrides.clone());
    if force_cli && account.oauth.is_some() {
        headers.insert(header::USER_AGENT, header::HeaderValue::from_static(UA));
    }
    if !hosted {
        for key in [
            "openai-beta",
            "session_id",
            "conversation_id",
            "x-codex-beta-features",
            "x-codex-turn-state",
            "x-openai-internal-codex-responses-lite",
        ] {
            headers.remove(key);
        }
    }
    if let Some(token) = &account.token {
        headers.insert(header::AUTHORIZATION, token.clone());
    }
    headers
}

fn citations(value: &Value, seen: &mut HashSet<String>, results: &mut Vec<Value>) {
    match value {
        Value::Object(obj) => {
            if value["type"] == "url_citation"
                && let Some(url) = value["url"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                && seen.insert(url.to_owned())
            {
                let mut result = json!({"ref_id":format!("turn0search{}", results.len()),"type":"text_result","url":url});
                if let Some(title) = value["title"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    result["title"] = title.into();
                }
                results.push(result);
            }
            for child in obj.values() {
                citations(child, seen, results);
            }
        }
        Value::Array(items) => {
            for child in items {
                citations(child, seen, results);
            }
        }
        _ => (),
    }
}

fn from_sse(bytes: &[u8]) -> Value {
    let stream = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    let mut output = String::new();
    let mut terminal = None;
    let mut results = Vec::new();
    let mut seen = HashSet::new();
    for block in stream.split("\n\n") {
        let data = block
            .lines()
            .filter_map(|s| s.strip_prefix("data:"))
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("\n");
        let Ok(event) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        citations(&event, &mut seen, &mut results);
        match event["type"].as_str() {
            Some("response.output_text.delta") => {
                output.push_str(event["delta"].as_str().unwrap_or(""))
            }
            Some("response.completed") => terminal = event.get("response").cloned(),
            _ => (),
        }
    }
    if output.trim().is_empty()
        && let Some(response) = terminal
    {
        output.clear();
        for item in response["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["type"] == "message")
        {
            for part in item["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| v["type"] == "output_text")
            {
                output.push_str(part["text"].as_str().unwrap_or(""));
            }
        }
    }
    let mut result = json!({"output":output});
    if !results.is_empty() {
        result["results"] = results.into();
    }
    result
}

pub(super) async fn finish(
    g: &Gateway,
    claim: &Claim,
    account: &Account,
    start: Instant,
    mut response: reqwest::Response,
    client_key: &str,
) -> Result<Reply> {
    crate::accounts::openai_health::observe_codex_quota(&g.store, account, response.headers());
    let trace = account.forwarded_request_id(response.headers(), client_key);
    let mut status = response.status();
    let mut headers = response_headers(response.headers(), &g.store.8.response_headers, account);
    let mut bytes = match tokio::time::timeout(
        Duration::from_secs(120),
        response::read(&mut response, g.store.8.response_read_limit()),
    )
    .await
    .map_err(|_| upstream())
    .and_then(|result| result)
    {
        Ok(bytes) => bytes,
        Err(error) => {
            g.openai.ws.transient
                .report(&g.store, &account.id, false, None)
                .await;
            return Err(error);
        }
    };
    if hosted(account) {
        status = StatusCode::OK;
        bytes = serde_json::to_vec(&from_sse(&bytes))?;
        headers.remove(header::CONTENT_LENGTH);
        headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    } else {
        headers
            .entry(header::CONTENT_TYPE)
            .or_insert("application/json".parse().unwrap());
    }
    let meter = paid::chat_meter(Default::default(), &account.model, Default::default(), true);
    paid::persist(g, claim, meter, account, start, None, trace.as_deref()).await?;
    Ok(Reply::Accepted((status, headers, bytes).into_response()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_search_preserves_settings_and_deduplicates_citations() {
        let doc = json!({"commands":[{"q":"fixture"}],"settings":{"search_context_size":"low","user_location":{"country":"US"}}});
        let bytes = wire(doc.as_object().unwrap(), "mapped-model", true)
            .ok()
            .unwrap();
        let request: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(request["model"], "mapped-model");
        assert_eq!(request["tools"][0]["user_location"]["country"], "US");
        assert_eq!(request["tools"][0]["search_context_size"], "low");
        assert!(
            request["input"][0]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("fixture")
        );

        let citation =
            json!({"type":"url_citation","url":"https://example.invalid/result","title":"Fixture"});
        let complete = json!({"type":"response.completed","response":{"output":[{"type":"message","content":[{"type":"output_text","text":"terminal text","annotations":[citation.clone(),citation]}]}]}});
        let terminal = format!("data: {complete}\r\n\r\ndata: [DONE]\r\n\r\n");
        let response = from_sse(terminal.as_bytes());
        assert_eq!(response["output"], "terminal text");
        assert_eq!(response["results"].as_array().unwrap().len(), 1);
        assert_eq!(response["results"][0]["ref_id"], "turn0search0");
        let delta = json!({"type":"response.output_text.delta","delta":"streamed text"});
        assert_eq!(
            from_sse(format!("data: {delta}\n\n{terminal}").as_bytes())["output"],
            "streamed text"
        );
    }
}
