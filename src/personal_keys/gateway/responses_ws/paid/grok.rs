//! xAI Responses WebSocket events use either UUIDs or Responses IDs.
use super::{Result, Value, grok_uuid, response_id, upstream};

pub(super) fn response_id_for(id: &Value, grok: bool) -> Result<&str> {
    if grok && let Some(uuid) = id.as_str().filter(|id| grok_uuid(id)) {
        return Ok(uuid);
    }
    response_id(id)
}

// xAI can omit the status on its completed frame and repeat the response
// ID inside a delta. Check both ID locations before exposing or charging it.
pub(super) fn normalize(raw: &mut Value, active: &mut Option<String>) -> Result<()> {
    let kind = raw["type"].as_str().ok_or_else(upstream)?;
    if kind != "error" && !kind.starts_with("response.") {
        return Err(upstream());
    }
    for id in [
        raw.get("response_id"),
        raw.get("response").and_then(|r| r.get("id")),
    ]
    .into_iter()
    .flatten()
    {
        let id = response_id_for(id, true)?;
        if active.get_or_insert_with(|| id.to_owned()) != id {
            return Err(upstream());
        }
    }
    let status = match kind {
        "response.completed" | "response.done" => "completed",
        "response.incomplete" => "incomplete",
        "response.failed" => "failed",
        "response.cancelled" | "response.canceled" => "cancelled",
        "response.created" | "response.in_progress" => "in_progress",
        _ => return Ok(()),
    };
    response_id_for(&raw["response"]["id"], true)?;
    if raw["response"].get("status").is_none() {
        raw["response"]["status"] = status.into();
    }
    Ok(())
}

pub(super) fn public(raw: &Value) -> Result<Value> {
    let mut public = raw.clone();
    if let Some(response) = public.get_mut("response").and_then(Value::as_object_mut) {
        response.retain(|k, _| {
            matches!(
                k.as_str(),
                "id" | "object"
                    | "model"
                    | "created_at"
                    | "status"
                    | "output"
                    | "incomplete_details"
                    | "usage"
            )
        });
    }
    public.as_object_mut().ok_or_else(upstream)?.retain(|k, _| {
        matches!(
            k.as_str(),
            "type"
                | "response"
                | "response_id"
                | "sequence_number"
                | "output_index"
                | "content_index"
                | "summary_index"
                | "item_id"
                | "call_id"
                | "item"
                | "delta"
                | "text"
                | "name"
                | "arguments"
                | "input"
                | "part"
                | "annotation"
                | "annotation_index"
                | "refusal"
        )
    });
    Ok(public)
}
