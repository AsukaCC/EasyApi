use anyhow::{Context, Result, ensure};
use serde::Deserialize;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
pub(crate) struct SseLimits {
    max_line_size: i64,
    sse_event_max_bytes: i64,
    sse_event_max_lines: i64,
    sse_queue_max_bytes: i64,
}

impl SseLimits {
    pub(super) fn configure(&mut self, get: impl Fn(&str) -> Option<String>) -> Result<()> {
        for (key, field) in [
            ("GATEWAY_MAX_LINE_SIZE", &mut self.max_line_size),
            ("GATEWAY_SSE_EVENT_MAX_BYTES", &mut self.sse_event_max_bytes),
            ("GATEWAY_SSE_EVENT_MAX_LINES", &mut self.sse_event_max_lines),
            ("GATEWAY_SSE_QUEUE_MAX_BYTES", &mut self.sse_queue_max_bytes),
        ] {
            if let Some(value) = get(key) {
                *field = value.parse().with_context(|| format!("invalid {key}"))?;
            }
            ensure!(usize::try_from(*field).is_ok(), "invalid {key}");
        }
        ensure!(
            self.max_line_size == 0 || self.max_line_size >= 1024 * 1024,
            "gateway.max_line_size must be at least 1MB"
        );
        Ok(())
    }

    pub(crate) fn line(self) -> usize {
        if self.max_line_size == 0 {
            500 << 20
        } else {
            self.max_line_size as usize
        }
    }
    pub(crate) fn event(self) -> usize {
        if self.sse_event_max_bytes == 0 {
            self.line()
        } else {
            self.sse_event_max_bytes as usize
        }
    }
    pub(crate) fn lines(self) -> usize {
        if self.sse_event_max_lines == 0 {
            4096
        } else {
            self.sse_event_max_lines as usize
        }
    }
    pub(crate) fn queue(self) -> usize {
        if self.sse_queue_max_bytes == 0 {
            8 << 20
        } else {
            self.sse_queue_max_bytes as usize
        }
    }
}
