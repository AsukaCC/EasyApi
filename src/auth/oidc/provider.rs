use super::token;
use crate::{
    auth::email_oauth::callback::{bounded_body, json_body},
    settings::oidc::Config,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(super) type Failure = (&'static str, &'static str);
const EXCHANGE: Failure = ("token_exchange_failed", "failed to exchange oauth code");
const TOKEN: Failure = ("invalid_id_token", "failed to validate id_token");
const INFO: Failure = ("userinfo_failed", "failed to fetch user info");

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::auth) struct Profile {
    pub issuer: String,
    pub subject: String,
    pub email: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub synthetic_email: String,
    pub provider_fallback: String,
    pub compat_email: String,
    pub email_verified: bool,
    pub username: String,
    pub suggested_display_name: String,
    pub suggested_avatar_url: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Tokens {
    access_token: String,
    id_token: String,
    token_type: String,
}

async fn exchange(client: &Client, cfg: &Config, code: &str, verifier: &str) -> Option<Tokens> {
    let id = cfg.text("oidc_connect_client_id");
    let secret = cfg.text("oidc_connect_client_secret");
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("client_id", id),
        ("code", code),
        ("redirect_uri", cfg.text("oidc_connect_redirect_url")),
    ];
    if !verifier.is_empty() {
        form.push(("code_verifier", verifier));
    }
    let mut request = client
        .post(cfg.text("oidc_connect_token_url"))
        .header("accept", "application/json");
    match cfg.text("oidc_connect_token_auth_method") {
        "client_secret_basic" => request = request.basic_auth(id, Some(secret)),
        "client_secret_post" => form.push(("client_secret", secret)),
        "none" => {}
        _ => return None,
    }
    let body = bounded_body(request.form(&form)).await?;
    let tokens = if let Ok(v) = serde_json::from_slice::<Tokens>(&body) {
        v
    } else {
        let fields: Vec<_> = form_urlencoded::parse(&body).collect();
        let value = |key: &str| {
            fields
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.trim().to_owned())
                .unwrap_or_default()
        };
        Tokens {
            access_token: value("access_token"),
            id_token: value("id_token"),
            token_type: value("token_type"),
        }
    };
    (!tokens.access_token.trim().is_empty() || !tokens.id_token.trim().is_empty()).then_some(tokens)
}

pub(super) async fn authenticate(
    cfg: &Config,
    code: &str,
    verifier: &str,
    nonce: &str,
) -> Result<Profile, Failure> {
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|_| EXCHANGE)?;
    let tokens = exchange(&client, cfg, code, verifier)
        .await
        .ok_or(EXCHANGE)?;
    let claims = if cfg.flag("oidc_connect_validate_id_token") {
        if tokens.id_token.trim().is_empty() {
            return Err(("missing_id_token", "missing id_token"));
        }
        let keys = json_body(
            client
                .get(cfg.text("oidc_connect_jwks_url"))
                .header("accept", "application/json"),
        )
        .await
        .ok_or(TOKEN)?;
        Some(token::validate(cfg, tokens.id_token.trim(), nonce, &keys).ok_or(TOKEN)?)
    } else {
        None
    };
    let endpoint = cfg.text("oidc_connect_userinfo_url");
    let mut info = zeroize::Zeroizing::new(Vec::new());
    if !endpoint.is_empty() {
        if tokens.access_token.trim().is_empty()
            || !(tokens.token_type.trim().is_empty()
                || tokens.token_type.trim().eq_ignore_ascii_case("bearer"))
        {
            return Err(INFO);
        }
        info = bounded_body(
            client
                .get(endpoint)
                .bearer_auth(tokens.access_token.trim())
                .header("accept", "application/json"),
        )
        .await
        .ok_or(INFO)?;
        serde_json::from_slice::<serde::de::IgnoredAny>(&info).map_err(|_| INFO)?;
    }
    let body = std::str::from_utf8(&info).map_err(|_| INFO)?;
    let first = |paths: &[&str]| {
        paths
            .iter()
            .filter(|p| !p.is_empty())
            .map(|p| gjson::get(body, p).str().trim().to_owned())
            .find(|s| !s.is_empty())
            .unwrap_or_default()
    };
    let from_info = first(&[
        cfg.text("oidc_connect_userinfo_id_path"),
        "sub",
        "id",
        "user_id",
        "uid",
        "user.id",
    ]);
    let subject = claims.as_ref().map_or(from_info.as_str(), |c| c.sub.trim());
    if subject.is_empty() {
        return Err(("missing_subject", "missing subject claim"));
    }
    if !from_info.is_empty() && from_info != subject {
        return Err((
            "subject_mismatch",
            "userinfo subject does not match id_token",
        ));
    }
    let issuer = cfg.text("oidc_connect_issuer_url");
    let id_email = claims
        .as_ref()
        .and_then(|c| c.email.as_deref())
        .unwrap_or_default()
        .trim();
    let info_email = first(&[
        cfg.text("oidc_connect_userinfo_email_path"),
        "email",
        "user.email",
        "data.email",
        "attributes.email",
    ]);
    let compat = if info_email.is_empty() {
        id_email
    } else {
        &info_email
    };
    let verified = gjson::get(body, "email_verified");
    // Apply a verification flag to the address it describes. An explicit UserInfo
    // denial takes precedence even when the address came from the ID token.
    let signed_email_verified = compat.eq_ignore_ascii_case(id_email)
        && claims.as_ref().and_then(|c| c.email_verified) == Some(true);
    let email_verified = if verified.exists() {
        verified.bool() && (!info_email.is_empty() || signed_email_verified)
    } else {
        signed_email_verified
    };
    let name = claims
        .as_ref()
        .and_then(|c| c.name.as_deref())
        .unwrap_or_default()
        .trim();
    let info_name = first(&[
        cfg.text("oidc_connect_userinfo_username_path"),
        "preferred_username",
        "username",
        "name",
        "user.username",
        "user.name",
    ]);
    let username = [
        info_name.as_str(),
        claims
            .as_ref()
            .and_then(|c| c.preferred_username.as_deref())
            .unwrap_or_default()
            .trim(),
        name,
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .map(str::to_owned)
    .unwrap_or_else(|| format!("oidc_{}", hex::encode(&Sha256::digest(subject)[..6])));
    let display = first(&[
        "name",
        "nickname",
        "display_name",
        "preferred_username",
        "username",
    ]);
    let display = [display.as_str(), name, &username]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .to_owned();
    let identity = format!("{}\u{1f}{}", issuer.to_lowercase(), subject);
    Ok(Profile {
        issuer: issuer.into(),
        subject: subject.into(),
        email: format!(
            "oidc-{}@oidc-connect.invalid",
            hex::encode(&Sha256::digest(identity)[..16])
        ),
        username,
        synthetic_email: String::new(),
        provider_fallback: cfg.text("oidc_connect_provider_name").into(),
        compat_email: compat.into(),
        email_verified,
        suggested_display_name: display,
        suggested_avatar_url: first(&[
            "picture",
            "avatar_url",
            "avatar",
            "profile_image_url",
            "user.avatar",
            "user.avatar_url",
        ]),
    })
}
