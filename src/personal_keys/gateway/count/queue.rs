//! Per-account admission for native Anthropic user messages. No request content is retained.
use super::{Gateway, Route};
use crate::gemini_config::user_message_queue::Mode;
use crate::load::message_queue::Lease;
use serde_json::{Map, Value};
use tokio::time::{Instant, sleep_until, timeout};

pub(super) fn user_message(payload: &Map<String, Value>) -> bool {
    let Some(last) = payload
        .get("messages")
        .and_then(Value::as_array)
        .and_then(|v| v.last())
    else {
        return false;
    };
    last["role"] == "user"
        && !last["content"].as_array().is_some_and(|blocks| {
            blocks
                .iter()
                .any(|b| matches!(b["type"].as_str(), Some("tool_result" | "tool_use_result")))
        })
}

pub(super) async fn wait(g: &Gateway, route: &Route) -> Option<Lease> {
    let oauth = route.direct_oauth.as_ref()?;
    let policy = &g.store.8.user_message_queue;
    let mode = oauth.queue_mode.or(policy.mode)?;
    let work = async {
        let (lease, previous) = match mode {
            Mode::Serialize => {
                let (lease, previous) = g
                    .store
                    .2
                    .message_queues
                    .acquire(&route.account_id, policy.ttl, policy.cleanup)
                    .await;
                (Some(lease), previous)
            }
            Mode::Throttle => (None, None),
        };
        if mode == Mode::Throttle || previous.is_some() {
            let used = if oauth.base_rpm > 0 {
                crate::accounts::dispatch::capacity::minute_requests(&g.store, &route.account_id)
                    .await
                    .unwrap_or_default()
            } else {
                0
            };
            let delay = policy.delay(used, oauth.base_rpm);
            sleep_until(previous.unwrap_or_else(Instant::now) + delay).await;
        }
        lease
    };
    timeout(policy.wait, work).await.ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_last_original_user_turn_enters_the_queue() {
        for (messages, expected) in [
            (json!([]), false),
            (
                json!([{"role":"user","content":"hello"},{"role":"assistant"}]),
                false,
            ),
            (
                json!([{"role":"user","content":[{"type":"text"},{"type":"tool_result"}]}]),
                false,
            ),
            (
                json!([{"role":"user","content":[{"type":"tool_use_result"}]}]),
                false,
            ),
            (json!([{"role":"user","content":[{"type":"text"}]}]), true),
            (json!([{"role":"user","content":"hello"}]), true),
            (json!([{"role":"user"}]), true),
        ] {
            assert_eq!(
                user_message(&Map::from_iter([("messages".into(), messages)])),
                expected
            );
        }
    }
}
