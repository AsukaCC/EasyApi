use super::Error;
use crate::proxies::ForwardProxy;
use serde_json::{Value, json};
use std::{collections::VecDeque, sync::Mutex};

#[derive(Default)]
pub(super) struct History(Mutex<Window>);
#[derive(Default)]
struct Window {
    events: VecDeque<Value>,
    dropped: u64,
    last_was_recorded: bool,
}

impl History {
    pub(super) fn push(
        &self,
        error: &Error,
        account: &str,
        platform: &str,
        proxy: Option<&ForwardProxy>,
        passthrough: bool,
        trace: Option<&str>,
    ) {
        let Some(status) = error.upstream_status() else {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .last_was_recorded = false;
            return;
        };
        let mut event = json!({"at_unix_ms":chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_millis(),
            "account_id":account,"platform":platform,"upstream_status_code":status,"kind":"http_error",
            "proxy_id":proxy.map(|p| &p.id),"proxy_name":proxy.map_or("direct/no_proxy",|p| p.display_name.as_str())});
        if let Some(detail) = error.4.as_ref().and_then(|p| p.diagnostic.as_deref()) {
            event["detail"] = json!(detail);
        }
        if let Some(trace) = trace.or_else(|| error.4.as_ref().and_then(|p| p.trace.as_deref())) {
            event["upstream_request_id"] = json!(crate::ops_log_redact::field("request_id", trace));
        }
        if passthrough {
            event["passthrough"] = json!(true);
        }
        if let Some(sample) = error.4.as_ref().and_then(|p| p.sample.as_ref()) {
            event["message"] = json!(crate::monitor_sample(sample));
        }
        self.append(event);
    }
    pub(super) fn transport_failure(
        &self,
        account: &crate::accounts::openai_ws::Account,
        message: &'static str,
    ) {
        let proxy = account.proxy.as_ref();
        self.append(json!({"at_unix_ms":chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_millis(),
            "account_id":account.id,"platform":account.platform,"upstream_status_code":0,
            "kind":"request_error","proxy_id":proxy.map(|p|&p.id),
            "proxy_name":proxy.map_or("direct/no_proxy",|p|p.display_name.as_str()),"message":message}));
    }
    fn append(&self, event: Value) {
        let mut w = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if w.events.len() == 256 {
            w.events.pop_front();
            w.dropped += 1;
        }
        w.events.push_back(event);
        w.last_was_recorded = true;
    }
    pub(super) fn switched(&self) {
        let mut w = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if w.last_was_recorded
            && let Some(e) = w.events.back_mut()
        {
            e["kind"] = json!("failover");
        }
    }
    pub(super) fn snapshot(&self) -> Option<String> {
        let w = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if w.events.is_empty() {
            return None;
        }
        let mut events = w.events.clone();
        if w.dropped > 0 {
            events[0]["dropped_earlier_attempts"] = json!(w.dropped);
        }
        Some(json!(events).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::personal_keys::gateway::stream_read::Failure;

    #[test]
    fn stream_fault_preserves_attempt_and_switch_without_duplicating_history() {
        let history = History::default();
        let trace = "00000000-0000-4000-8000-000000000001";
        let error = Failure::Http2.chat_error(Some(trace));
        history.push(&error, "first", "openai", None, false, None);
        history.switched();
        history.push(&error, "second", "openai", None, true, None);
        let rows: Vec<Value> = serde_json::from_str(&history.snapshot().unwrap()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["kind"], "failover");
        assert_eq!(rows[1]["kind"], "http_error");
        assert_eq!(rows[1]["account_id"], "second");
        assert_eq!(rows[1]["upstream_status_code"], 502);
        assert_eq!(rows[1]["upstream_request_id"], trace);
        assert_eq!(rows[1]["proxy_name"], "direct/no_proxy");
        assert_eq!(rows[1]["passthrough"], true);
    }
}
