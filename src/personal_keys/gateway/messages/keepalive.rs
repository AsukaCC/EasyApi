use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static CLI_VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^claude-cli/([0-9]+)\.([0-9]+)\.([0-9]+)")
        .expect("valid CLI version expression")
});

pub(super) struct Keepalive {
    enabled: bool,
    active: Option<(i64, &'static str, &'static str)>,
}

impl Keepalive {
    pub(super) fn new(agent: &str, passthrough: bool) -> Self {
        let enabled = !passthrough
            && CLI_VERSION.captures(agent).is_some_and(|v| {
                [1, 2, 3].map(|i| v[i].parse::<i64>().unwrap_or(0)) >= [2, 1, 193]
            });
        Self {
            enabled,
            active: None,
        }
    }

    pub(super) fn observe(&mut self, event: &Value) {
        if !self.enabled {
            return;
        }
        let index = event["index"].as_i64();
        match (event["type"].as_str(), index) {
            (Some("content_block_start"), Some(i)) => {
                self.active = match event["content_block"]["type"].as_str() {
                    Some("text") => Some((i, "text_delta", "text")),
                    Some("thinking") => Some((i, "thinking_delta", "thinking")),
                    Some("tool_use") => Some((i, "input_json_delta", "partial_json")),
                    _ => None,
                };
            }
            (Some("content_block_delta"), Some(i)) => match event["delta"]["type"].as_str() {
                Some("text_delta") => self.active = Some((i, "text_delta", "text")),
                Some("thinking_delta") => self.active = Some((i, "thinking_delta", "thinking")),
                Some("input_json_delta") => {
                    self.active = Some((i, "input_json_delta", "partial_json"))
                }
                _ => {}
            },
            (Some("content_block_stop"), Some(i)) if self.active.is_some_and(|a| a.0 == i) => {
                self.active = None
            }
            (Some("message_stop"), _) => self.active = None,
            _ => {}
        }
    }

    pub(super) fn frame(&self) -> Vec<u8> {
        if let Some((i, kind, field)) = self.active
            && i >= 0
        {
            let data = serde_json::json!({"type":"content_block_delta","index":i,"delta":{"type":kind,(field):""}});
            format!("event: content_block_delta\ndata: {data}\n\n").into_bytes()
        } else {
            b"event: ping\ndata: {\"type\": \"ping\"}\n\n".to_vec()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cli_version_and_route_choose_the_heartbeat() {
        for (agent, enabled) in [
            ("claude-cli/2.1.192", false),
            ("Claude-CLI/2.1.193 (external, cli)", true),
            ("claude-cli/2.2.0", true),
            ("claude-cli/12.0.0", true),
            ("other claude-cli/3.0.0", false),
            ("claude-cli/2.2", false),
        ] {
            for passthrough in [false, true] {
                let mut state = Keepalive::new(agent, passthrough);
                state.observe(&json!({"type":"content_block_start","index":1,"content_block":{"type":"text"}}));
                assert_eq!(
                    state.frame().starts_with(b"event: content_block_delta"),
                    enabled && !passthrough
                );
            }
        }
    }

    #[test]
    fn heartbeat_carries_the_current_block_and_never_contains_usage() {
        let mut state = Keepalive::new("claude-cli/2.1.193", false);
        for (block, delta, field) in [
            ("text", "text_delta", "text"),
            ("thinking", "thinking_delta", "thinking"),
            ("tool_use", "input_json_delta", "partial_json"),
        ] {
            state.observe(
                &json!({"type":"content_block_start","index":3,"content_block":{"type":block}}),
            );
            state.observe(&json!({"type":"content_block_stop","index":2}));
            let frame = String::from_utf8(state.frame()).unwrap();
            let data = frame
                .lines()
                .nth(1)
                .unwrap()
                .strip_prefix("data: ")
                .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(data).unwrap(),
                json!({"type":"content_block_delta","index":3,"delta":{"type":delta,(field):""}})
            );
            state.observe(&json!({"type":"content_block_stop","index":3}));
            assert!(state.frame().starts_with(b"event: ping"));
        }
        state.observe(
            &json!({"type":"content_block_delta","index":4,"delta":{"type":"text_delta"}}),
        );
        assert!(state.frame().starts_with(b"event: content_block_delta"));
        state.observe(
            &json!({"type":"content_block_start","index":5,"content_block":{"type":"unknown"}}),
        );
        assert!(state.frame().starts_with(b"event: ping"));
    }
}
