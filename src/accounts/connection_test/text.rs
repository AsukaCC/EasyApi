use super::{Mode, Value, json};
use tokio::sync::mpsc::Sender;

pub(super) const CHAT_START: &str = "正在通过 /v1/chat/completions 测试连接";
pub(super) const CHAT_DONE: &str = "已通过 /v1/chat/completions 验证";

pub(super) fn payload(mode: Mode, model: &str, prompt: &str) -> Value {
    let prompt = prompt.trim();
    let text = if prompt.is_empty() { "hi" } else { prompt };
    if mode == Mode::Chat {
        return json!({"model":model,"stream":true,"messages":[{"role":"user","content":text}]});
    }
    json!({"model":model,"stream":true,
        "instructions":include_str!("../../personal_keys/gateway/model_list/profiles/instructions.txt"),
        "input":[{"role":"user","content":[{"type":"input_text","text":text}]}]})
}

struct Decoder<'a> {
    echoes_secret: &'a (dyn Fn(&str) -> bool + Sync),
    mode: Mode,
    meter: &'a mut crate::system_tests::Meter,
    seen_chat_json: bool,
    seen_finish: bool,
}

impl Decoder<'_> {
    fn eof(&self) -> Result<(), &'static str> {
        match self.mode {
            Mode::Claude | Mode::Gemini => Ok(()),
            Mode::Chat if self.seen_finish => Ok(()),
            Mode::Chat if self.seen_chat_json => {
                Err("Chat Completions stream from /v1/chat/completions ended before [DONE]")
            }
            Mode::Chat => Err(
                "Invalid Chat Completions response from /v1/chat/completions: expected SSE JSON data",
            ),
            _ => Err("Stream ended before response.completed"),
        }
    }

    async fn line(&mut self, line: &[u8], sender: &Sender<Value>) -> Result<bool, &'static str> {
        let line = String::from_utf8_lossy(line);
        let data = if self.mode == Mode::Gemini {
            line.trim().strip_prefix("data: ")
        } else {
            crate::responses_sse::data(line.trim())
        };
        let Some(data) = data else {
            return Ok(false);
        };
        if data == "[DONE]" {
            return if matches!(self.mode, Mode::Claude | Mode::Chat | Mode::Gemini) {
                Ok(true)
            } else {
                self.eof().map(|()| true)
            };
        }
        let parsed = serde_json::from_str::<Value>(data);
        let Ok(v) = parsed else {
            return if self.mode == Mode::Chat {
                Err(
                    "Invalid Chat Completions response from /v1/chat/completions: expected JSON data",
                )
            } else {
                Ok(false)
            };
        };
        self.meter.observe(&v, |model| !(self.echoes_secret)(model));
        if self.mode == Mode::Gemini {
            return super::gemini::event(&v, sender).await;
        }
        let content = |s: &str| sender.send(json!({"type":"content","text":s}));
        if self.mode == Mode::Claude {
            match v["type"].as_str() {
                Some("content_block_delta") => {
                    if let Some(s) = v["delta"]["text"].as_str() {
                        if (self.echoes_secret)(s) {
                            return Err("Upstream response contains credentials");
                        }
                        content(s).await.map_err(|_| "Connection closed")?;
                    }
                }
                Some("message_stop") => return Ok(true),
                Some("error") => return Err("Anthropic API returned an error"),
                _ => {}
            }
            return Ok(false);
        }
        if self.mode == Mode::Chat {
            if !v.is_object() {
                return Err(
                    "Invalid Chat Completions response from /v1/chat/completions: expected JSON data",
                );
            }
            self.seen_chat_json = true;
            if v["error"].is_object() {
                return Err("Chat Completions API (/v1/chat/completions) returned an error");
            }
            for choice in v["choices"].as_array().into_iter().flatten() {
                for field in ["delta", "message"] {
                    if let Some(s) = choice[field]["content"].as_str().filter(|s| !s.is_empty()) {
                        content(s).await.map_err(|_| "Connection closed")?;
                    }
                }
                self.seen_finish |= choice["finish_reason"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty());
            }
            return Ok(false);
        }
        match v["type"].as_str() {
            Some("response.completed" | "response.done") => return Ok(true),
            Some("response.failed" | "error") => return Err("OpenAI response failed"),
            Some("response.output_text.delta") => {
                if let Some(s) = v["delta"].as_str().filter(|s| !s.is_empty()) {
                    if (self.echoes_secret)(s) {
                        return Err("Upstream response contains credentials");
                    }
                    content(s).await.map_err(|_| "Connection closed")?;
                }
            }
            _ => {}
        }
        Ok(false)
    }
}

pub(super) async fn forward(
    mode: Mode,
    mut response: reqwest::Response,
    sender: &Sender<Value>,
    line_limit: usize,
    echoes_secret: &(impl Fn(&str) -> bool + Sync),
    meter: &mut crate::system_tests::Meter,
) -> Result<(), &'static str> {
    let mut decoder = Decoder {
        echoes_secret,
        meter,
        mode,
        seen_chat_json: false,
        seen_finish: false,
    };
    let mut pending = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "Stream read error")? {
        for part in chunk.split_inclusive(|&b| b == b'\n') {
            if part.len() > line_limit - pending.len() {
                return Err("Account test stream line exceeds the size limit");
            }
            pending.extend_from_slice(part);
            if pending.last() == Some(&b'\n') {
                if decoder.line(&pending, sender).await? {
                    return Ok(());
                }
                pending.clear();
            }
        }
    }
    decoder.eof()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn done_marker_requires_a_completed_response_only_for_responses() {
        let (sender, _) = tokio::sync::mpsc::channel(1);
        let mut decoder = Decoder {
            meter: &mut crate::system_tests::Meter::default(),
            echoes_secret: &|_| false,
            mode: Mode::Responses,
            seen_chat_json: false,
            seen_finish: false,
        };
        assert!(decoder.line(b"data: [DONE]", &sender).await.is_err());
        assert!(
            decoder
                .line(br#"data: {"type":"response.failed"}"#, &sender)
                .await
                .is_err()
        );
        assert_eq!(decoder.line(b"data: invalid", &sender).await, Ok(false));
        assert_eq!(
            decoder
                .line(br#"data: {"type":"response.done"}"#, &sender)
                .await,
            Ok(true)
        );
        decoder.mode = Mode::Chat;
        assert!(decoder.line(b"data: invalid", &sender).await.is_err());
        assert!(
            decoder
                .line(
                    br#"data: {"error":{"message":"synthetic-private"}}"#,
                    &sender
                )
                .await
                .is_err()
        );
        assert_eq!(decoder.line(b"data: [DONE]", &sender).await, Ok(true));
    }
}

#[cfg(test)]
mod claude_tests {
    use super::*;
    #[tokio::test]
    async fn text_deltas_stop_and_error_follow_the_modal_contract() {
        let (sender, mut received) = tokio::sync::mpsc::channel(2);
        let mut decoder = Decoder {
            meter: &mut crate::system_tests::Meter::default(),
            echoes_secret: &|text| text.contains("synthetic-private"),
            mode: Mode::Claude,
            seen_chat_json: false,
            seen_finish: false,
        };
        assert_eq!(
            decoder
                .line(
                    br#"data: {"type":"content_block_delta","delta":{"text":"synthetic-private"}}"#,
                    &sender
                )
                .await,
            Err("Upstream response contains credentials")
        );
        assert!(received.try_recv().is_err());
        assert_eq!(
            decoder
                .line(
                    br#"data:{"type":"content_block_delta","delta":{"text":"fixture"}}"#,
                    &sender
                )
                .await,
            Ok(false)
        );
        assert_eq!(
            received.recv().await,
            Some(json!({"type":"content","text":"fixture"}))
        );
        assert_eq!(
            decoder
                .line(br#"data: {"type":"message_stop"}"#, &sender)
                .await,
            Ok(true)
        );
        assert_eq!(decoder.line(b"data: [DONE]", &sender).await, Ok(true));
        assert!(decoder.eof().is_ok());
        assert_eq!(
            decoder
                .line(
                    br#"data: {"type":"error","error":{"message":"private text"}}"#,
                    &sender
                )
                .await,
            Err("Anthropic API returned an error")
        );
    }
}
