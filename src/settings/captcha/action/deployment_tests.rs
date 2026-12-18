use super::*;

#[test]
fn deployment_defaults_match_release_with_optional_captcha() {
    assert!(!required(None, None).unwrap());
    assert!(required(None, Some("true")).unwrap());
    assert!(required(Some(" Release "), Some("1")).unwrap());
    assert!(!required(Some("debug"), Some("true")).unwrap());
    assert!(!required(Some("release"), Some("false")).unwrap());
    assert!(required(Some("release"), Some("invalid")).is_err());
}

#[tokio::test]
async fn forced_auth_captcha_does_not_extend_to_passkey_actions() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("captcha.sqlite"))
        .await
        .unwrap();
    store.6 = true;
    let ip = std::net::Ipv4Addr::LOCALHOST.into();
    assert!(matches!(
        store.verify_auth_captcha(Proof::default(), ip).await,
        Err(Error::Captcha(Failure::TurnstileConfig))
    ));
    assert!(
        store
            .verify_action_captcha(Proof::default(), ip)
            .await
            .is_ok()
    );
    sqlx::query("INSERT INTO captcha_public_settings(name,value) VALUES('tencent_captcha_enabled','true') ON CONFLICT(name) DO UPDATE SET value=excluded.value")
            .execute(&store.0).await.unwrap();
    assert!(matches!(
        store.verify_auth_captcha(Proof::default(), ip).await,
        Err(Error::Captcha(Failure::TencentConfig))
    ));
}
