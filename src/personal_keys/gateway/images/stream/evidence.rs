//! Inspect SSE data separately from the original frame sent to the client.
use crate::image_request::output::ImageCounter;
use crate::personal_keys::gateway::{TextTokens, responses_ws::image_usage};
use serde_json::Value;

#[derive(Default)]
pub(super) struct Evidence {
    pub counter: ImageCounter,
    tokens: TextTokens,
    reported_input: u32,
    generated: u32,
    invalid_usage: bool,
}

fn update<T: Default + PartialEq>(previous: &mut T, observed: T) {
    if observed != T::default() {
        *previous = observed;
    }
}

impl Evidence {
    pub(super) fn observe(&mut self, doc: &Value, plain: bool, direct: bool) {
        if plain {
            self.counter.json(doc)
        } else {
            self.counter.event(doc)
        }
        let Some((tokens, input, mut generated)) = image_usage(doc) else {
            self.invalid_usage = true;
            return;
        };
        if direct
            && doc["usage"].is_object()
            && doc["usage"]["output_tokens_details"]
                .get("image_tokens")
                .is_none()
        {
            generated = tokens.output as u32; // image_usage bounds the total to u32.
        }
        // The upstream image-stream meter carries the last nonzero observation
        // of each aggregate. TTL breakdowns belong to synchronous receipts.
        update(&mut self.reported_input, input);
        update(&mut self.generated, generated);
        update(&mut self.tokens.output, tokens.output);
        update(&mut self.tokens.cached, tokens.cached);
        update(&mut self.tokens.images.input, tokens.images.input);
        update(&mut self.tokens.images.cached, tokens.images.cached);
        update(&mut self.tokens.writes.total, tokens.writes.total);
    }

    pub fn usage(&self) -> Option<(TextTokens, u32, u32)> {
        if self.invalid_usage {
            return None;
        }
        let mut tokens = self.tokens;
        tokens.input = u64::from(self.reported_input)
            .saturating_sub(tokens.cached + u64::from(tokens.writes.total));
        Some((tokens, self.reported_input, self.generated))
    }

    #[cfg(test)]
    fn frame(&mut self, raw: &[u8], limit: usize) {
        super::decoder::Decoder::default()
            .frame(raw, limit, |doc| {
                if let Some(doc) = doc {
                    self.observe(&doc, false, false);
                }
                Ok(())
            })
            .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_events_merge_nonzero_usage_across_aliases() {
        let mut evidence = Evidence::default();
        evidence.frame(br#"data: {"usage":{"input_tokens":17,"output_tokens":1,"input_tokens_details":{"image_tokens":7,"cached_tokens_details":{"image_tokens":3,"text_tokens":2}}}}
data: {"response":{"usage":{"prompt_tokens":18,"completion_tokens":4,"output_tokens_details":{"image_tokens":2}}}}
data: {"usage":{"input_tokens":0,"output_tokens":0}}

"#, 1024);
        let (tokens, input, generated) = evidence.usage().unwrap();
        assert_eq!(
            (input, tokens.input, tokens.cached, tokens.output),
            (18, 13, 5, 4)
        );
        assert_eq!(
            (tokens.images.input, tokens.images.cached, generated),
            (7, 3, 2)
        );
    }
    #[test]
    fn partial_snapshots_keep_reported_aggregates_and_ignore_stale_cache_details() {
        let mut evidence = Evidence::default();
        for frame in [
            r#"{"usage":{"input_tokens":25,"input_tokens_details":{"cached_tokens_details":{"text_tokens":6,"image_tokens":3},"image_tokens":7,"cache_write_tokens":4,"cache_write_tokens_details":{"ttl_30m_tokens":1,"ttl_12h_tokens":3}}}}"#,
            r#"{"response":{"usage":{"prompt_tokens_details":{"cached_tokens_details":{"image_tokens":2},"image_tokens":5}}}}"#,
            r#"{"usage":{"input_tokens_details":{"cached_tokens":0},"cache_read_tokens":19},"tool_usage":{"image_gen":{"input_tokens_details":{"image_tokens":8},"output_tokens_details":{"image_tokens":4}}}}"#,
        ] {
            evidence.frame(format!("data: {frame}\n\n").as_bytes(), 4096);
        }
        let (tokens, input, generated) = evidence.usage().unwrap();
        assert_eq!((input, tokens.input, tokens.cached), (25, 19, 2));
        assert_eq!(
            (tokens.images.input, tokens.images.cached, generated),
            (8, 2, 4)
        );
        assert_eq!(
            (tokens.writes.total, tokens.writes.short, tokens.writes.long),
            (4, 0, 0)
        );
    }
}
