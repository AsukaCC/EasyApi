//! Separate event data from a bounded plain-JSON fallback. Delivery of raw
//! API-key bytes is independent of whether an event contains valid JSON.
use serde_json::Value;

#[derive(Default)]
pub(super) struct Decoder {
    fallback: Vec<u8>,
    saw_data: bool,
    too_large: bool,
}

impl Decoder {
    pub(super) fn frame(
        &mut self,
        raw: &[u8],
        limit: usize,
        mut visit: impl FnMut(Option<Value>) -> Result<(), ()>,
    ) -> Result<(), ()> {
        let mut lines = Vec::new();
        for line in raw.split_inclusive(|&b| b == b'\n') {
            let content = line.trim_ascii_end();
            if let Some(data) = content.strip_prefix(b"data:") {
                self.saw_data = true;
                self.fallback = Vec::new();
                lines.push(data.trim_ascii_start());
            } else if !self.saw_data && !self.too_large && !content.is_empty() {
                if line.len() <= limit.saturating_sub(self.fallback.len()) {
                    self.fallback.extend_from_slice(line);
                } else {
                    self.too_large = true;
                    self.fallback = Vec::new();
                }
            }
        }
        if lines.len() > 1
            && let Ok(doc) = serde_json::from_slice(&lines.join(&b'\n'))
        {
            return visit(Some(doc));
        }
        for line in lines {
            if !line.is_empty() && line != b"[DONE]" {
                visit(serde_json::from_slice(line).ok())?;
            }
        }
        Ok(())
    }

    pub(super) fn exceeded_limit(&self) -> bool {
        self.too_large && !self.saw_data
    }

    pub(super) fn fallback(&mut self) -> Option<serde_json::Result<Value>> {
        (!self.saw_data && !self.too_large && !self.fallback.is_empty())
            .then(|| serde_json::from_slice(&std::mem::take(&mut self.fallback)))
    }
}
