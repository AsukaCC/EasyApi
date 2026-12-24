use super::{Value, json};
use crate::accounts::{dto::Object, oauth_response, openai_image_sizes};
use serde::Deserialize;
use tokio::sync::mpsc::Sender;

pub(super) const DEFAULT_PROMPT: &str =
    "Generate a cute orange cat astronaut sticker on a clean pastel background.";

pub(super) fn prompt(text: &str) -> &str {
    match text.trim() {
        "" => DEFAULT_PROMPT,
        text => text,
    }
}

pub(super) fn size(extra: Option<&Object>) -> Option<&'static str> {
    extra
        .and_then(|m| m.get(openai_image_sizes::KEY))
        .and_then(openai_image_sizes::test_size)
}

pub(super) fn payload(model: &str, text: &str, extra: Option<&Object>) -> Value {
    let mut body = json!({"model":model,"prompt":prompt(text),"n":1});
    if let Some(size) = size(extra) {
        body["size"] = size.into();
    }
    body
}

#[derive(Deserialize)]
struct Images {
    usage: Option<Value>,
    data: Option<Vec<Option<Item>>>,
}

#[derive(Deserialize)]
struct Item {
    b64_json: Option<String>,
    revised_prompt: Option<String>,
}

pub(super) async fn forward(
    response: reqwest::Response,
    limit: usize,
    sender: &Sender<Value>,
    meter: &mut crate::system_tests::Meter,
) -> Result<(), &'static str> {
    let result: Option<Images> = oauth_response::read_json(response, limit)
        .await
        .map_err(|e| e.message())?;
    if let Some(usage) = result.as_ref().and_then(|result| result.usage.as_ref()) {
        meter.observe(&json!({"usage":usage}), |_| false);
    }
    let images = result
        .and_then(|r| r.data)
        .filter(|items| !items.is_empty())
        .ok_or("No images returned from API")?;
    for item in images.into_iter().flatten() {
        if let Some(prompt) = item.revised_prompt.filter(|s| !s.is_empty()) {
            sender
                .send(json!({"type":"content","text":prompt}))
                .await
                .map_err(|_| "Connection closed")?;
        }
        if let Some(image) = item.b64_json.filter(|s| !s.is_empty()) {
            sender.send(json!({"type":"image","image_url":format!("data:image/png;base64,{image}"),"mime_type":"image/png"}))
                .await.map_err(|_|"Connection closed")?;
        }
    }
    Ok(())
}
