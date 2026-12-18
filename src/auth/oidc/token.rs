//! ID token validation against the administrator's JWKS endpoint and algorithm allowlist.
use crate::settings::oidc::Config;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use p521::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use ring::signature;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Claims {
    pub sub: String,
    iss: String,
    nonce: String,
    aud: Audience,
    azp: Option<String>,
    exp: Option<f64>,
    nbf: Option<f64>,
    pub email: Option<String>,
    pub email_verified: Option<bool>,
    pub preferred_username: Option<String>,
    pub name: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

fn verify_signature(jwk: &Value, alg: &str, message: &[u8], sig: &[u8]) -> Option<()> {
    let component = |k: &str| B64.decode(jwk[k].as_str()?).ok();
    if jwk["kty"] == "RSA" {
        let algorithm = match alg {
            "RS256" => &signature::RSA_PKCS1_2048_8192_SHA256,
            "RS384" => &signature::RSA_PKCS1_2048_8192_SHA384,
            "RS512" => &signature::RSA_PKCS1_2048_8192_SHA512,
            "PS256" => &signature::RSA_PSS_2048_8192_SHA256,
            "PS384" => &signature::RSA_PSS_2048_8192_SHA384,
            "PS512" => &signature::RSA_PSS_2048_8192_SHA512,
            _ => return None,
        };
        let key = signature::RsaPublicKeyComponents {
            n: component("n")?,
            e: component("e")?,
        };
        return key.verify(algorithm, message, sig).ok();
    }
    if jwk["kty"] != "EC" {
        return None;
    }
    let size = match (alg, jwk["crv"].as_str()?) {
        ("ES256", "P-256") => 32,
        ("ES384", "P-384") => 48,
        ("ES512", "P-521") => 66,
        _ => return None,
    };
    let mut point = vec![4];
    for name in ["x", "y"] {
        let bytes = component(name)?;
        if bytes.is_empty() || bytes.len() > size {
            return None;
        }
        point.resize(point.len() + size - bytes.len(), 0);
        point.extend_from_slice(&bytes);
    }
    if alg == "ES512" {
        return VerifyingKey::from_sec1_bytes(&point)
            .ok()?
            .verify(message, &Signature::from_slice(sig).ok()?)
            .ok();
    }
    let algorithm = if alg == "ES256" {
        &signature::ECDSA_P256_SHA256_FIXED
    } else {
        &signature::ECDSA_P384_SHA384_FIXED
    };
    signature::UnparsedPublicKey::new(algorithm, point)
        .verify(message, sig)
        .ok()
}

pub(super) fn validate(cfg: &Config, token: &str, nonce: &str, jwks: &Value) -> Option<Claims> {
    let (input, signature) = token.rsplit_once('.')?;
    let (head, body) = input.split_once('.')?;
    let header: Header = serde_json::from_slice(&B64.decode(head).ok()?).ok()?;
    if !cfg
        .text("oidc_connect_allowed_signing_algs")
        .split(',')
        .any(|a| a.trim().eq_ignore_ascii_case(&header.alg))
    {
        return None;
    }
    let sig = B64.decode(signature).ok()?;
    let signed = jwks["keys"]
        .as_array()?
        .iter()
        .filter(|k| {
            let field = |s: &str| k[s].as_str().unwrap_or_default().trim();
            (field("use").is_empty() || field("use").eq_ignore_ascii_case("sig"))
                && (field("alg").is_empty() || field("alg").eq_ignore_ascii_case(&header.alg))
                && header
                    .kid
                    .as_deref()
                    .is_none_or(|kid| kid.is_empty() || kid == field("kid"))
        })
        .any(|key| verify_signature(key, &header.alg, input.as_bytes(), &sig).is_some());
    if !signed {
        return None;
    }
    let claims: Claims = serde_json::from_slice(&B64.decode(body).ok()?).ok()?;
    let now = jsonwebtoken::get_current_timestamp() as f64;
    let skew: f64 = cfg.text("oidc_connect_clock_skew_seconds").parse().ok()?;
    let client = cfg.text("oidc_connect_client_id");
    let audience = match &claims.aud {
        Audience::One(a) => a == client,
        Audience::Many(a) => {
            a.iter().any(|v| v == client)
                && (a.len() == 1 || claims.azp.as_deref().map(str::trim) == Some(client))
        }
    };
    (audience
        && claims.iss == cfg.text("oidc_connect_issuer_url")
        && !claims.sub.trim().is_empty()
        && !nonce.is_empty()
        && claims.nonce.trim() == nonce
        && claims.exp.is_none_or(|t| now < t + skew)
        && claims.nbf.is_none_or(|t| now + skew >= t))
    .then_some(claims)
}
