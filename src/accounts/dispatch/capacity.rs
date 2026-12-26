//! Stable session tags for the offline importer.
impl crate::Store {
    pub fn legacy_anthropic_session_tag(&self, session: &str) -> Vec<u8> {
        crate::accounts::crypto::tag(&self.1, b"anthropic-sticky-session-v1", session.as_bytes())
    }
}
