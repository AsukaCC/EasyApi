use crate::gemini_config::SseLimits;

// Check each fragment before buffering it. The line ending counts toward the
// event byte limit, except for the blank line that terminates the event.
pub(in crate::personal_keys::gateway) struct EventBuffer {
    limits: SseLimits,
    bytes: Vec<u8>,
    line_start: usize,
    lines: usize,
}

impl EventBuffer {
    pub(in crate::personal_keys::gateway) fn new(limits: SseLimits) -> Self {
        Self {
            limits,
            bytes: Vec::new(),
            line_start: 0,
            lines: 0,
        }
    }

    pub(in crate::personal_keys::gateway) fn buffered(&self) -> usize {
        self.bytes.len()
    }

    pub(in crate::personal_keys::gateway) fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub(in crate::personal_keys::gateway) fn push(
        &mut self,
        part: &[u8],
    ) -> Result<Option<Vec<u8>>, ()> {
        let current = &self.bytes[self.line_start..];
        if part.len() > self.limits.line().saturating_sub(current.len()) {
            return Err(());
        }
        let boundary = (current.is_empty() && matches!(part, b"\n" | b"\r\n"))
            || (current == b"\r" && part == b"\n");
        if boundary {
            self.bytes.extend_from_slice(part);
            self.line_start = 0;
            self.lines = 0;
            return Ok(Some(std::mem::take(&mut self.bytes)));
        }
        // A split CRLF separator is allowed after a full event. Only one CR
        // can be pending under this exception.
        let pending_cr = current.is_empty() && part == b"\r";
        if !pending_cr && part.len() > self.limits.event().saturating_sub(self.bytes.len()) {
            return Err(());
        }
        if part.ends_with(b"\n") {
            if self.lines >= self.limits.lines() {
                return Err(());
            }
            self.lines += 1;
            self.line_start = self.bytes.len() + part.len();
        }
        self.bytes.extend_from_slice(part);
        Ok(None)
    }

    pub(in crate::personal_keys::gateway) fn finish(self) -> Result<Vec<u8>, ()> {
        if self.bytes.len() > self.line_start
            && self.bytes[self.line_start..] != *b"\r"
            && (self.lines >= self.limits.lines() || self.bytes.len() > self.limits.event())
        {
            return Err(());
        }
        Ok(self.bytes)
    }
}
