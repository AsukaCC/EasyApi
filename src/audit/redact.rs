use form_urlencoded::{Serializer, parse};

pub(crate) fn sensitive_field(name: &str) -> bool {
    let normalized: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    matches!(
        normalized.as_str(),
        "code"
            | "authorizationcode"
            | "codeverifier"
            | "key"
            | "authorization"
            | "cookie"
            | "session"
            | "proxykey"
            | "customkey"
            | "pin"
            | "cvv"
            | "pkey"
    ) || [
        "token",
        "secret",
        "password",
        "passwd",
        "apikey",
        "privatekey",
        "accesskey",
        "otp",
        "credential",
        "sessionkey",
        "serviceaccount",
        "apiv3key",
    ]
    .iter()
    .any(|needle| normalized.contains(needle))
}

fn contains_credential(value: &str, credentials: &[&str]) -> bool {
    credentials
        .iter()
        .any(|s| !s.is_empty() && value.contains(s))
        || [
            "GOCSPX-", "AIza", "AQ.Ab", "adm_sc_", "sk-", "://", "Bearer ",
        ]
        .iter()
        .any(|marker| value.contains(marker))
}

pub(super) fn query(raw: &str, credentials: &[&str]) -> Option<String> {
    let mut output = Serializer::new(String::new());
    for (name, value) in parse(raw.trim().as_bytes()) {
        // A nested payload can carry credentials under a non-sensitive outer name.
        let opaque_name = contains_credential(&name, credentials)
            || name.contains(['{', '}', '%', '=', ':', '"']);
        let redact = opaque_name
            || sensitive_field(&name)
            || contains_credential(&value, credentials)
            || value.contains(['{', '[', '=', ':', '%', '&', '|', '"']);
        output.append_pair(
            if opaque_name { "***" } else { &name },
            if redact { "***" } else { &value },
        );
    }
    let result = output.finish();
    (!result.is_empty()).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_headers_are_redacted_in_decoded_query_names_and_values() {
        let raw = "keep=42&search=fixture%2Dsecondary&fixture-primary=label";
        assert_eq!(
            query(raw, &["fixture-primary", "fixture-secondary"]).as_deref(),
            Some("keep=42&search=***&***=***")
        );
    }
}
