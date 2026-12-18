//! Images generated through the hosted Responses image_generation tool.
use super::{ImageOutput, ImageRequest, codex, upstream_error};
use crate::personal_keys::gateway::{TextTokens, responses_ws::image_usage};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

mod failure;
mod stream;
pub(super) use failure::Failure;
pub(super) use stream::{Missing, Stream};
type Usage = (TextTokens, u32, u32);

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().map(str::trim).unwrap_or("")
}

const META: [&str; 5] = ["background", "output_format", "quality", "size", "model"];

fn merge(meta: &mut Value, source: &Value) {
    for key in META {
        let value = field(source, key);
        if !value.is_empty() {
            meta[key] = value.into();
        }
    }
}

fn tool_usage(tool: &Value) -> Option<Usage> {
    fn count(v: &Value) -> Option<u32> {
        let raw = v.as_number()?.as_str();
        if raw.len() > 64 || raw.starts_with('-') {
            return None;
        }
        crate::groups::point_units(raw, 0).ok()?.try_into().ok()
    }
    let input = count(&tool["input_tokens"])?;
    let output = count(&tool["output_tokens"])?;
    let generated = count(&tool["output_tokens_details"]["image_tokens"])?;
    let mut tokens = TextTokens {
        input: input.into(),
        output: output.into(),
        ..Default::default()
    };
    tokens.images.input = count(&tool["input_tokens_details"]["image_tokens"])
        .unwrap_or(0)
        .min(input);
    Some((tokens, input, generated))
}

fn terminal_usage(event: &Value) -> Option<Usage> {
    let res = &event["response"];
    if event["type"] == "response.completed"
        && let Some(usage) = tool_usage(&res["tool_usage"]["image_gen"])
    {
        return Some(usage);
    }
    image_usage(event)
}

struct Image {
    data: String,
    prompt: String,
    meta: Value,
}
impl Image {
    fn read(item: &mut Value) -> Option<Self> {
        if item["type"] != "image_generation_call" || field(item, "result").is_empty() {
            return None;
        }
        let mut meta = json!({});
        merge(&mut meta, item);
        let Value::String(data) = item["result"].take() else {
            return None;
        };
        let prompt = field(item, "revised_prompt").to_owned();
        Some(Self { data, prompt, meta })
    }
    fn key(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(field(&self.meta, "output_format"));
        hash.update(b"|");
        hash.update(self.data.trim());
        hash.finalize().into()
    }
}

pub(super) type Reply = (Value, ImageOutput, Usage);

pub(super) fn synchronous(
    raw: &[u8],
    request: &ImageRequest,
    model: &str,
) -> super::Result<Result<Reply, Failure>> {
    let text = std::str::from_utf8(raw).map_err(|_| upstream_error())?;
    let mut pending = Vec::new();
    let mut seen = HashSet::new();
    let mut completed = Vec::new();
    let mut lifecycle = json!({});
    let mut created = 0;
    let mut usage = Some(Usage::default());
    let mut tool = Value::Null;
    let mut failure = None;
    let mut refusal = String::new();
    let mut finalized = false;
    crate::responses_sse::events(text, |mut event| {
        let kind = field(&event, "type").to_owned();
        let response = &event["response"];
        if matches!(
            kind.as_str(),
            "response.completed"
                | "response.done"
                | "response.failed"
                | "response.incomplete"
                | "response.canceled"
                | "response.cancelled"
        ) && (response["usage"].is_object()
            || response["tool_usage"]["image_gen"].is_object()
            || event["usage"].is_object())
        {
            usage = terminal_usage(&event);
        }
        if finalized {
            return;
        }
        if failure.is_none() {
            failure = Failure::event(&event);
        }
        if matches!(
            kind.as_str(),
            "response.created" | "response.in_progress" | "response.completed"
        ) {
            merge(&mut lifecycle, &response["tools"][0]);
            if let Some(at) = response["created_at"].as_i64().filter(|n| *n > 0) {
                created = at;
            }
        }
        if kind == "response.output_text.delta" {
            refusal.push_str(field(&event, "delta"));
        }
        let items = match kind.as_str() {
            "response.completed" => {
                tool = event["response"]["tool_usage"]["image_gen"].clone();
                event
                    .get_mut("response")
                    .and_then(|r| r.get_mut("output"))
                    .and_then(Value::as_array_mut)
                    .map(Vec::as_mut_slice)
                    .unwrap_or_default()
            }
            "response.output_item.done" => std::slice::from_mut(&mut event["item"]),
            _ => return,
        };
        for item in items {
            if item["type"] == "message" {
                for part in item["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|p| p["type"] == "output_text")
                {
                    refusal.push_str(field(part, "text"));
                }
            }
            if let Some(mut img) = Image::read(item) {
                if kind == "response.completed" {
                    completed.push(img);
                } else {
                    merge(&mut img.meta, &lifecycle);
                    if seen.insert(img.key()) {
                        pending.push(img);
                    }
                }
            }
        }
        finalized = kind == "response.completed" && !(completed.is_empty() && pending.is_empty());
    });
    let images = if completed.is_empty() {
        pending
    } else {
        completed
    };
    if images.is_empty() {
        return Ok(Err(failure.unwrap_or_else(|| {
            if refusal.trim().is_empty() {
                Failure::empty()
            } else {
                Failure::refusal(refusal)
            }
        })));
    }
    let usage = usage.ok_or_else(upstream_error)?;
    let mut meta = images[0].meta.clone();
    merge(&mut meta, &lifecycle);
    if field(&meta, "model").is_empty() {
        meta["model"] = model.into();
    }
    if created == 0 {
        created = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
    }
    let mut data = Vec::with_capacity(images.len());
    let mut sizes = Vec::with_capacity(images.len());
    for (i, img) in images.into_iter().enumerate() {
        let mut size = field(&img.meta, "size").to_owned();
        if let Some(actual) = codex::dimensions(&img.data) {
            size = actual;
        }
        if i == 0 && !size.is_empty() {
            meta["size"] = size.as_str().into();
        }
        sizes.push(size);
        let mut item = if request.response_format == "url" {
            json!({"url":format!("data:{};base64,{}",codex::mime(field(&img.meta,"output_format")),img.data.trim())})
        } else {
            json!({"b64_json":img.data.trim()})
        };
        if !img.prompt.is_empty() {
            item["revised_prompt"] = img.prompt.into();
        }
        data.push(item);
    }
    meta["created"] = created.into();
    meta["data"] = Value::Array(data);
    if tool.is_object() {
        meta["usage"] = tool;
    }
    Ok(Ok((
        meta,
        ImageOutput::from_completed_sizes(sizes, &request.size),
        usage,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_request::{Endpoint, codex::fallback_allowed};

    fn request(stream: bool) -> ImageRequest {
        let input = json!({"model":"gpt-image-1","prompt":"  update  ","stream":stream,"response_format":"url","images":[{"image_url":"data:image/png;base64,AA=="}],"mask":{"image_url":"https://example.invalid/mask"},"size":"1024x1024","input_fidelity":"high","partial_images":1});
        ImageRequest::json(Endpoint::Edits, input.as_object().unwrap().clone()).unwrap()
    }
    fn frames(docs: &[Value]) -> Vec<u8> {
        docs.iter()
            .map(|d| format!("data: {d}\n\n"))
            .collect::<String>()
            .into_bytes()
    }
    #[test]
    fn edits_use_the_image_tool_and_fall_back_only_on_missing_native_endpoints() {
        let r = request(false);
        let body = r.responses_body("gpt-image-1").unwrap();
        assert_eq!(body["input"][0]["content"][0]["text"], "update");
        assert_eq!(
            body["input"][0]["content"][1],
            json!({"type":"input_image","image_url":"data:image/png;base64,AA=="})
        );
        assert_eq!(
            body["tools"][0],
            json!({"type":"image_generation","action":"edit","model":"gpt-image-1","size":"1024x1024","partial_images":1,"input_image_mask":{"image_url":"https://example.invalid/mask"}})
        );
        assert_eq!(body["stream"], true);
        for status in [400, 401, 403, 404, 405, 429, 502] {
            assert_eq!(
                fallback_allowed("gpt-image-2", status),
                matches!(status, 404 | 405)
            );
            assert!(!fallback_allowed("gpt-image-2.6-sunburst", status));
        }
    }

    #[test]
    fn sync_tool_meter_replaces_driver_cost_and_final_output_supersedes_pending() {
        let pending = json!({"type":"response.output_item.done","item":{"type":"image_generation_call","result":"AA=="}});
        let done = json!({"type":"response.completed","response":{"created_at":8,"usage":{"input_tokens":500,"output_tokens":900},"tool_usage":{"image_gen":{"input_tokens":5,"output_tokens":9,"input_tokens_details":{"image_tokens":8},"output_tokens_details":{"image_tokens":7}}},"output":[{"type":"image_generation_call","result":"AQ==","revised_prompt":"fixture","output_format":"webp","size":"512x512"}]}});
        let input = frames(&[pending, done]);
        let (doc, img, (tokens, input, generated)) =
            synchronous(&input, &request(false), "routed-image")
                .ok()
                .unwrap()
                .ok()
                .unwrap();
        assert_eq!(
            (
                img.count,
                input,
                tokens.images.input,
                tokens.output,
                generated
            ),
            (1, 5, 5, 9, 7)
        );
        assert_eq!(
            doc["data"],
            json!([{"url":"data:image/webp;base64,AQ==","revised_prompt":"fixture"}])
        );
        assert_eq!(doc["model"], "routed-image");
        assert_eq!(doc["usage"]["output_tokens"], 9);
        assert_eq!(doc["created"], 8);
    }

    #[tokio::test]
    async fn stream_projects_preview_then_deduplicates_done_and_pending_images() {
        use crate::personal_keys::gateway::messages::stream::Output;
        use axum::{
            body::to_bytes,
            http::{HeaderMap, StatusCode},
        };
        let mut s = Stream::new(&request(true), "routed-image", 8192);
        s.event(json!({"type":"response.created","response":{"created_at":78,"tools":[{"size":"512x512","output_format":"webp"}]}})).unwrap();
        let preview=s.event(json!({"type":"response.image_generation_call.partial_image","partial_image_b64":"AA==","partial_image_index":3})).unwrap().unwrap();
        assert_eq!(preview["type"], "image_edit.partial_image");
        assert_eq!(preview["url"], "data:image/webp;base64,AA==");
        assert_eq!(preview["partial_image_index"], 3);
        let item = json!({"type":"image_generation_call","result":"AA=="});
        s.event(json!({"type":"response.output_item.done","item":item}))
            .unwrap();
        assert!(!s.done);
        s.event(json!({"type":"response.completed","response":{"output":[item,{"type":"image_generation_call","result":"AQ=="}],"tool_usage":{"image_gen":{"input_tokens":4,"output_tokens":7,"output_tokens_details":{"image_tokens":6}}}}})).unwrap();
        assert!(s.done);
        let (head, resp) = tokio::sync::oneshot::channel();
        let mut head = Some(head);
        let mut out = Output::new(StatusCode::OK, HeaderMap::new(), &mut head, 1 << 16);
        s.flush(&mut out).await;
        out.send(Vec::new(), true).await;
        let bytes = to_bytes(resp.await.unwrap().into_body(), 1 << 16)
            .await
            .unwrap();
        let wire = std::str::from_utf8(&bytes).unwrap();
        assert_eq!(wire.matches("event: image_edit.completed").count(), 2);
        assert!(wire.contains("data:image/webp;base64,AQ=="));
        assert_eq!(s.sizes, ["512x512", "512x512"]);
        assert_eq!(s.usage.unwrap().2, 6);
    }
}
