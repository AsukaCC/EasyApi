// Adapted from Codex Proxy RS 63955e6d (Apache-2.0), modified for EasyApi.
use serde_json::{Map, Value};

/// 借用原始 body 序列化 `response.create` 消息，不复制字段
///
/// type 始终放在首位，其余字段保持本地 serde_json 的顺序。
/// body 自带 `type` 键时以 body 值置于首位，其余字段按插入顺序原样透传
struct ResponseCreateFrame<'a> {
    body: &'a Map<String, Value>,
}

impl serde::Serialize for ResponseCreateFrame<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let mut map = serializer.serialize_map(Some(self.body.len() + 1))?;
        match self.body.get("type") {
            Some(body_type) => map.serialize_entry("type", body_type)?,
            None => map.serialize_entry("type", "response.create")?,
        }
        for (key, value) in self.body {
            if key == "type" {
                continue;
            }
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

pub(in super::super) fn frame(body: &Map<String, Value>) -> Result<String, serde_json::Error> {
    serde_json::to_string(&ResponseCreateFrame { body })
}
