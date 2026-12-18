//! Public error details for interrupted OpenAI-compatible response streams.
use super::Error;
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(super) enum Failure {
    Http2,
    Interrupted,
    Truncated,
}
impl Failure {
    pub(super) fn read(error: Option<&reqwest::Error>) -> Self {
        let mut cause = error.and_then(std::error::Error::source);
        while let Some(err) = cause {
            let text = err.to_string().to_ascii_lowercase();
            if err
                .downcast_ref::<h2::Error>()
                .is_some_and(h2::Error::is_reset)
                || text.contains("stream error: stream id ")
                || text.contains("http2:") && text.contains("stream")
            {
                return Self::Http2;
            }
            cause = err.source();
        }
        Self::Interrupted
    }
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Http2 => "upstream_http2_stream_error",
            Self::Interrupted => "upstream_stream_read_error",
            Self::Truncated => "upstream_stream_truncated",
        }
    }
    pub(super) fn is_code(code: &str) -> bool {
        matches!(
            code,
            "upstream_http2_stream_error"
                | "upstream_stream_read_error"
                | "upstream_stream_truncated"
        )
    }
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Http2 => "Upstream HTTP/2 stream failed",
            Self::Interrupted => "Upstream response stream was interrupted",
            Self::Truncated => "Upstream response stream ended before completion",
        }
    }
    pub(super) fn body(self) -> Value {
        json!({"type":"upstream_error","code":self.code(),"message":self.message()})
    }
    pub(super) fn chat_error(self, trace: Option<&str>) -> Error {
        Error::new(502, self.code(), self.message()).with_stream_failure(&self.diagnostic(), trace)
    }
    pub(super) fn diagnostic(self) -> String {
        let prefix = "Upstream Chat Completions stream ended before any terminal chunk";
        match self {
            Self::Truncated => prefix.to_owned(),
            _ => format!("{prefix}: {}", self.message()),
        }
    }
}
