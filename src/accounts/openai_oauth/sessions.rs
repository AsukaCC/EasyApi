use crate::accounts::{
    Error, Result,
    browser_sessions::{BrowserSessions, ClaimError},
};
use axum::http::StatusCode;
use subtle::ConstantTimeEq;
use tokio::sync::OwnedMutexGuard;

pub(crate) struct Session {
    pub state: String,
    pub verifier: String,
    pub redirect: String,
    pub proxy: Option<reqwest::Url>,
}
pub(crate) type OpenAiSessions = BrowserSessions<Session>;

impl BrowserSessions<Session> {
    pub(super) fn claim(&self, id: &str, state: &str) -> Result<OwnedMutexGuard<Session>> {
        let session = self.acquire(id).map_err(|e| match e {
            ClaimError::Missing => Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "OPENAI_OAUTH_SESSION_NOT_FOUND",
                "session not found or expired",
            ),
            ClaimError::Busy => Error::ProxyFailure(
                StatusCode::CONFLICT,
                "OPENAI_OAUTH_EXCHANGE_IN_PROGRESS",
                "authorization code exchange already in progress",
            ),
        })?;
        if !bool::from(session.state.as_bytes().ct_eq(state.as_bytes())) {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "OPENAI_OAUTH_INVALID_STATE",
                "invalid oauth state",
            ));
        }
        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[tokio::test]
    async fn failed_exchange_releases_claim_and_success_consumes_only_one_session() {
        let sessions = Arc::new(OpenAiSessions::default());
        for id in ["retry", "expired"] {
            sessions.insert(
                id.into(),
                Session {
                    state: "synthetic-state".into(),
                    verifier: "synthetic-verifier".into(),
                    redirect: "http://localhost/cb".into(),
                    proxy: None,
                },
            );
        }
        sessions.expire("expired");
        assert!(matches!(
            sessions.claim("expired", "synthetic-state"),
            Err(Error::ProxyFailure(_, "OPENAI_OAUTH_SESSION_NOT_FOUND", _))
        ));
        assert!(matches!(
            sessions.claim("retry", "other"),
            Err(Error::ProxyFailure(_, "OPENAI_OAUTH_INVALID_STATE", _))
        ));
        let first = sessions.claim("retry", "synthetic-state").ok().unwrap();
        assert!(matches!(
            sessions.claim("retry", "synthetic-state"),
            Err(Error::ProxyFailure(StatusCode::CONFLICT, _, _))
        ));
        drop(first);
        let retry = sessions.claim("retry", "synthetic-state").ok().unwrap();
        assert_eq!(retry.verifier, "synthetic-verifier");
        sessions.consume("retry");
        drop(retry);
        assert!(matches!(
            sessions.claim("retry", "synthetic-state"),
            Err(Error::ProxyFailure(_, "OPENAI_OAUTH_SESSION_NOT_FOUND", _))
        ));
    }
}
