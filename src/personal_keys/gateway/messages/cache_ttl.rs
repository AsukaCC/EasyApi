//! Native Anthropic request cache breakpoints and provider usage categories.
use super::HaikuCache;
use crate::accounts::dispatch::anthropic_oauth::CacheTtl;
use serde_json::{Map, Value};

fn inject(block: &mut Map<String, Value>) {
    if let Some(cc) = block
        .get_mut("cache_control")
        .and_then(Value::as_object_mut)
        && cc.get("type").and_then(Value::as_str) == Some("ephemeral")
    {
        cc.insert("ttl".into(), "1h".into());
    }
}

pub(in crate::personal_keys::gateway) fn inject_hour(body: &mut Map<String, Value>) {
    inject(body);
    for key in ["system", "tools"] {
        if let Some(items) = body.get_mut(key).and_then(Value::as_array_mut) {
            items
                .iter_mut()
                .filter_map(Value::as_object_mut)
                .for_each(inject);
        }
    }
    if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
        for message in messages {
            if let Some(blocks) = message.get_mut("content").and_then(Value::as_array_mut) {
                blocks
                    .iter_mut()
                    .filter_map(Value::as_object_mut)
                    .for_each(inject);
            }
        }
    }
}

impl CacheTtl {
    pub(super) fn classify(self, cache: &mut HaikuCache) -> bool {
        let split = cache.haiku_5m + cache.haiku_1h;
        let total = if split == 0 {
            cache.haiku_create
        } else {
            split
        };
        (cache.haiku_5m, cache.haiku_1h) = match self {
            Self::Short => (total, 0),
            Self::Long => (0, total),
        };
        total > 0
    }

    // SSE usage events may carry only part of the running meter. Rewrite their
    // explicit buckets for display while settlement uses the merged original usage.
    pub(super) fn rewrite(self, usage: &mut Value, unary: bool) -> bool {
        let short = usage["cache_creation"]["ephemeral_5m_input_tokens"]
            .as_u64()
            .unwrap_or(0);
        let long = usage["cache_creation"]["ephemeral_1h_input_tokens"]
            .as_u64()
            .unwrap_or(0);
        let Some(mut total) = short.checked_add(long) else {
            return false;
        };
        if total == 0 && unary && self == Self::Long {
            total = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
        }
        if total == 0
            || match self {
                Self::Long => long == total,
                Self::Short => short == total,
            }
        {
            return false;
        }
        let (short, long) = if self == Self::Long {
            (0, total)
        } else {
            (total, 0)
        };
        usage["cache_creation"]["ephemeral_5m_input_tokens"] = short.into();
        usage["cache_creation"]["ephemeral_1h_input_tokens"] = long.into();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn native_cache_breakpoints_and_partial_stream_meters() {
        let block = json!({"cache_control":{"type":"ephemeral","ttl":"5m"}});
        let mut body = json!({"cache_control":{"type":"ephemeral"},"system":[block],
            "messages":[{"content":[block,{"type":"text","text":"plain"}]}],
            "tools":[{"input_schema":block,"cache_control":{"type":"ephemeral"}}]});
        inject_hour(body.as_object_mut().unwrap());
        for cc in [
            &body,
            &body["system"][0],
            &body["messages"][0]["content"][0],
            &body["tools"][0],
        ] {
            assert_eq!(cc["cache_control"]["ttl"], "1h");
        }
        assert!(
            body["messages"][0]["content"][1]
                .get("cache_control")
                .is_none()
        );
        assert_eq!(body["tools"][0]["input_schema"], block);
        let mut usage = json!({"cache_creation_input_tokens":7});
        assert!(!CacheTtl::Long.rewrite(&mut usage, false));
        assert!(CacheTtl::Long.rewrite(&mut usage, true));
        assert_eq!(usage["cache_creation"]["ephemeral_1h_input_tokens"], 7);
        assert!(CacheTtl::Short.rewrite(&mut usage, false));
        assert_eq!(usage["cache_creation"]["ephemeral_5m_input_tokens"], 7);
        let mut cache = HaikuCache {
            haiku_create: 7,
            haiku_5m: 4,
            haiku_1h: 3,
            haiku_read: 1,
        };
        assert!(CacheTtl::Long.classify(&mut cache));
        assert!(CacheTtl::Long.classify(&mut cache));
        assert_eq!(
            (
                cache.haiku_create,
                cache.haiku_5m,
                cache.haiku_1h,
                cache.haiku_read
            ),
            (7, 0, 7, 1)
        );
    }
}
