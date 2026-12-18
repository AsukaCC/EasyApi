use super::*;
use serde_json::json;

#[test]
fn only_exact_official_mounts_share_an_ollama_identity() {
    for (base, expected) in [
        ("HTTPS://WWW.OLLAMA.COM:443/v1", true),
        (" https://ollama.com ", true),
        ("https://ollama.com/", false),
        ("https://ollama.com/v1/", false),
        ("https://ollama.com/V1", false),
        ("https://ollama.com/v1?", false),
        ("https://user@ollama.com", false),
        ("https://ollama.com:0443", false),
    ] {
        let fields = json!({"base_url":base});
        assert_eq!(
            eligible("openai", "apikey", fields.as_object().unwrap()),
            expected
        );
        assert!(!eligible(
            "opencode_go",
            "apikey",
            fields.as_object().unwrap()
        ));
        assert!(!eligible("openai", "oauth", fields.as_object().unwrap()));
    }
}

#[test]
fn session_accepts_only_supported_cookie_names_and_uses_the_legacy_ciphertext_format() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
    let test_key = [9u8; 32];
    let key = SessionCipher::from_hex(&hex::encode(test_key))
        .unwrap()
        .unwrap();
    let sample = format!(
        "session={}; pref=example; authjs.session-token.0=unit",
        uuid::Uuid::now_v7()
    );
    let normalized = session::normalize(&sample).ok().unwrap();
    assert!(!normalized.contains("pref="));
    let ciphertext = key.seal(&normalized).ok().unwrap();
    let roundtrip = key.open(&ciphertext).ok().unwrap();
    assert!(roundtrip.as_bytes() == normalized.as_bytes());
    let wrong = SessionCipher::from_hex(&hex::encode([4u8; 32]))
        .unwrap()
        .unwrap();
    assert!(matches!(
        wrong.open(&ciphertext),
        Err(Error::ProxyFailure(
            _,
            "OLLAMA_CLOUD_USAGE_SESSION_DECRYPT_FAILED",
            _
        ))
    ));
    let mut bytes = STANDARD.decode(ciphertext).unwrap();
    let (nonce, body) = bytes.split_at_mut(12);
    let opened = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &test_key).unwrap())
        .open_in_place(
            Nonce::try_assume_unique_for_key(nonce).unwrap(),
            Aad::empty(),
            body,
        )
        .unwrap();
    assert!(opened == normalized.as_bytes());
    for invalid in [
        "Cookie: invalid",
        "other=unit",
        "session=unit; Path=/",
        "session=unit; SESSION=other",
        "session=a\r\nextra=b",
        "authjs.session-token.x=unit",
    ] {
        assert!(session::normalize(invalid).is_err());
    }
}

fn fields(key: &str, extra: Value) -> PrivateFields {
    serde_json::from_value(
        json!({"credentials":{"base_url":"https://ollama.com/v1","api_key":key},"extra":extra}),
    )
    .unwrap()
}
#[test]
fn newest_configured_sibling_owns_switch_and_only_same_session_can_supply_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let keys = Keys::open(&dir.path().join("key"), true).unwrap();
    let mut state = Managed::default();
    for (session, enabled, day) in [
        ("", true, 7),
        ("first", false, 2),
        ("different", true, 6),
        ("first", true, 4),
    ] {
        let data = fields(
            "example",
            json!({SESSION:session,AUTO:enabled,SNAPSHOT:{"status":"ok","last_attempt_at":format!("2026-01-{day:02}T00:00:00Z"),"discard":"internal","data":{"plan":"pro","html":"internal"}}}),
        );
        state.merge(Managed::load(&data));
    }
    let view = state.view("example", true, &keys);
    assert_eq!(view["configured"], true);
    assert_eq!(view["auto_refresh_enabled"], false);
    assert_eq!(view["snapshot"]["last_attempt_at"], "2026-01-04T00:00:00Z");
    assert_eq!(view["snapshot"]["data"], json!({"plan":"pro"}));
    assert!(view["snapshot"].get("discard").is_none());
    assert!(view.get(SESSION).is_none());
}
