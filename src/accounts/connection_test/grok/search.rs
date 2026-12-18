use super::*;

pub(super) const MODEL: &str = "grok-4.5";

fn query(prompt: &str) -> &str {
    match prompt.trim() {
        "" => "xAI Grok",
        s => s,
    }
}

pub(super) fn payload(prompt: &str) -> Value {
    let input = format!(
        r#"Search the web for the user query below. Return ONLY valid JSON with this exact shape: {{"results":[{{"url":"https://...","title":"page title","snippet":"concise factual summary"}}]}}. Return at most 5 unique results. Every URL must be an actual web_search source. Populate a non-empty title and snippet for every result. Do not wrap the JSON in markdown.

User query:
{}"#,
        query(prompt)
    );
    json!({"model":MODEL,"input":input,"tools":[{"type":"web_search"}],"include":["web_search_call.action.sources"],"store":false,"stream":false})
}

fn summary(body: &Value) -> (usize, usize, Option<&str>) {
    let output = body["output"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let calls = body["response"]["output"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(output)
        .iter()
        .filter(|item| crate::accounts::grok_quota::native_search_call(item))
        .count();
    let sources = output
        .iter()
        .filter(|item| item["type"] == "web_search_call")
        .filter_map(|item| item["action"]["sources"].as_array())
        .map(Vec::len)
        .sum();
    let preview = output
        .iter()
        .filter(|item| item["type"] == "message")
        .filter_map(|item| item["content"].as_array())
        .flatten()
        .filter_map(|part| part["text"].as_str())
        .map(str::trim)
        .find(|s| !s.is_empty());
    (calls, sources, preview)
}

pub(super) async fn forward(
    response: reqwest::Response,
    prompt: &str,
    limit: usize,
    output: &Sender<Value>,
    echoes_secret: &(impl Fn(&str) -> bool + Sync),
) -> std::result::Result<(), &'static str> {
    let body: Value = crate::accounts::oauth_response::read_json(response, limit)
        .await
        .map_err(|e| e.message())?;
    let (calls, sources, preview) = summary(&body);
    if echoes_secret(query(prompt)) || preview.is_some_and(echoes_secret) {
        return Err("Upstream response contains credentials");
    }
    let line = format!(
        "web_search ok: query={:?} tool_calls={calls} sources={sources}\n",
        query(prompt)
    );
    output
        .send(json!({"type":"content","text":line}))
        .await
        .map_err(|_| "Connection closed")?;
    if let Some(text) = preview {
        let line = if text.len() > 300 {
            format!("{}...\n", &text[..text.floor_char_boundary(300)])
        } else {
            format!("{text}\n")
        };
        output
            .send(json!({"type":"content","text":line}))
            .await
            .map_err(|_| "Connection closed")?;
    }
    if calls == 0 && sources == 0 {
        return Err(
            "standalone web_search probe completed but no search sources/tool calls were observed",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_nested_calls_once_and_reads_sources_and_preview_from_top_level() {
        let body = json!({"output":[{"type":"web_search_call","action":{"sources":[{"url":"https://example.test"}]}},{"type":"message","content":[{"text":" "},{"text":" preview "}]}],"response":{"output":[{"type":"custom_tool_call","call_id":"xs_a"},{"type":"function_call","name":"web_search"},{"type":"custom_tool_call","call_id":"local"}]}});
        assert_eq!(summary(&body), (2, 1, Some("preview")));
        assert_eq!(summary(&json!({"output":[]})), (0, 0, None));
        let request = payload("  ");
        assert_eq!(request["model"], MODEL);
        assert!(
            request["input"]
                .as_str()
                .unwrap()
                .ends_with("User query:\nxAI Grok")
        );
        assert_eq!(request["stream"], false);
    }
}
