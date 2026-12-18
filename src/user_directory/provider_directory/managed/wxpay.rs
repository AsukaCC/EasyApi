use super::{Error, Input, Result};
use axum::http::StatusCode;
use base64::{Engine, engine::general_purpose::STANDARD};
use rsa::{
    RsaPrivateKey, RsaPublicKey,
    pkcs8::{DecodePrivateKey, DecodePublicKey},
};
use serde_json::json;
use zeroize::Zeroizing;

// The panel accepts PEM and unwrapped base64 DER. A single long base64
// line is not a valid input for the strict PEM line-width decoder.
fn der(raw: &str, label: &str) -> Option<Zeroizing<Vec<u8>>> {
    let raw = raw.trim();
    let body = if raw.starts_with("-----BEGIN") {
        raw.strip_prefix(&format!("-----BEGIN {label}-----"))?
            .strip_suffix(&format!("-----END {label}-----"))?
    } else {
        raw
    };
    let encoded = Zeroizing::new(
        body.bytes()
            .filter(|b| !b.is_ascii_whitespace())
            .collect::<Vec<_>>(),
    );
    STANDARD.decode(&*encoded).ok().map(Zeroizing::new)
}

pub(in crate::user_directory) fn keys(input: &Input) -> Result<(RsaPrivateKey, RsaPublicKey)> {
    let invalid = |key: &str| {
        Error::PaymentChannel(
            StatusCode::BAD_REQUEST,
            "WXPAY_CONFIG_INVALID_KEY",
            "invalid_key",
            json!({"key":key}),
        )
    };
    Ok((
        der(input.field("privateKey"), "PRIVATE KEY")
            .and_then(|bytes| RsaPrivateKey::from_pkcs8_der(&bytes).ok())
            .ok_or_else(|| invalid("privateKey"))?,
        der(input.field("publicKey"), "PUBLIC KEY")
            .and_then(|bytes| RsaPublicKey::from_public_key_der(&bytes).ok())
            .ok_or_else(|| invalid("publicKey"))?,
    ))
}

pub(super) fn validate(input: &Input) -> Result<()> {
    for key in [
        "appId",
        "mchId",
        "privateKey",
        "apiV3Key",
        "certSerial",
        "publicKey",
        "publicKeyId",
    ] {
        if input.field(key).is_empty() {
            return Err(Error::PaymentChannel(
                StatusCode::BAD_REQUEST,
                "WXPAY_CONFIG_MISSING_KEY",
                "missing_required_key",
                json!({"key":key}),
            ));
        }
    }
    let length = input.field("apiV3Key").len();
    if length != 32 {
        return Err(Error::PaymentChannel(
            StatusCode::BAD_REQUEST,
            "WXPAY_CONFIG_INVALID_KEY_LENGTH",
            "invalid_key_length",
            json!({"key":"apiV3Key","expected":"32","actual":length.to_string()}),
        ));
    }
    keys(input)?;
    Ok(())
}
