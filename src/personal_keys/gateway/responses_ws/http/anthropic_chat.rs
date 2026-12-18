//! Chat clients on an account whose selected model uses the Messages protocol.
mod events;
mod request;
mod schema;
use super::*;
use crate::accounts::openai_ws::Account;
pub(super) use request::body as request;

pub(super) fn headers(client: &HeaderMap, account: &Account) -> HeaderMap {
    let mut headers = passthrough::request_headers(client);
    for (name, default) in [
        ("anthropic-version", "2023-06-01"),
        ("content-type", "application/json"),
    ] {
        if headers.get(name).is_none_or(header::HeaderValue::is_empty) {
            headers.insert(name, header::HeaderValue::from_static(default));
        }
    }
    if let Some(token) = &account.token {
        headers.insert(account.token_header.clone(), token.clone());
    }
    headers.extend(account.overrides.clone());
    headers
}
pub(super) use events::Events;
