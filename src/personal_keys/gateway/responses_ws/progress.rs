//! Empty SDK placeholders can precede a rejection before the first client-visible Responses output.
use serde_json::Value;

pub(super) fn starts_output(kind: &str, event: &Value) -> bool {
    let nonempty = |v: &Value| !v.is_null() && v.as_str() != Some("");
    let part = &event["part"];
    match kind {
        "response.created"
        | "response.in_progress"
        | "response.metadata"
        | "codex.rate_limits"
        | "codex.response.metadata"
        | "response.queued" => !super::http_bridge::unbilled_prelude(kind, event),
        "keepalive" => false,
        "response.content_part.added" => match part["type"].as_str().map(str::trim) {
            Some("output_text") => nonempty(&part["text"]),
            Some("refusal") => nonempty(&part["refusal"]),
            _ => true,
        },
        "response.reasoning_summary_part.added" => {
            part["type"].as_str().map(str::trim) != Some("summary_text") || nonempty(&part["text"])
        }
        "response.output_item.added" => {
            let item = &event["item"];
            match item["type"].as_str().map(str::trim) {
                Some("function_call") => nonempty(&item["arguments"]),
                Some("custom_tool_call") => nonempty(&item["input"]),
                Some("compaction") => nonempty(&item["encrypted_content"]),
                Some("reasoning") => {
                    nonempty(&item["encrypted_content"])
                        || item["summary"].as_array().is_some_and(|a| {
                            a.iter().any(|p| {
                                p["type"].as_str().map(str::trim) != Some("summary_text")
                                    || nonempty(&p["text"])
                            })
                        })
                }
                Some("message") => item["content"].as_array().is_some_and(|a| {
                    a.iter().any(|p| match p["type"].as_str().map(str::trim) {
                        Some("output_text") => nonempty(&p["text"]),
                        Some("refusal") => nonempty(&p["refusal"]),
                        _ => true,
                    })
                }),
                _ => true,
            }
        }
        _ => true,
    }
}
