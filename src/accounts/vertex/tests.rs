use super::*;
use crate::accounts::dto::PrivateFields;
use serde_json::json;

fn fields(credentials: Value) -> PrivateFields {
    serde_json::from_value(json!({"credentials":credentials,"extra":null})).unwrap()
}

#[test]
fn express_and_project_urls_follow_mapped_model_and_region() {
    let options = fields(json!({"location":"eu","vertex_model_locations":{"override":"us"}}));
    assert_eq!(
        endpoint(
            Publisher::Google {
                action: Action::Stream,
                cached_location: None
            },
            &options,
            "",
            "model/a"
        )
        .unwrap()
        .as_str(),
        "https://aiplatform.googleapis.com/v1/publishers/google/models/model%2Fa:streamGenerateContent?alt=sse"
    );
    for (model, expected, location) in [
        (
            "models/gemini-3.5-flash",
            "aiplatform.eu.rep.googleapis.com",
            "eu",
        ),
        ("other", "aiplatform.googleapis.com", "global"),
        ("override", "aiplatform.us.rep.googleapis.com", "us"),
    ] {
        let url = endpoint(
            Publisher::Google {
                action: Action::Stream,
                cached_location: None,
            },
            &options,
            "project/a",
            model,
        )
        .unwrap();
        assert_eq!(url.host_str(), Some(expected));
        assert!(
            url.path()
                .starts_with(&format!("/v1/projects/project%2Fa/locations/{location}/"))
        );
    }
    assert!(
        endpoint(
            Publisher::Google {
                action: Action::Stream,
                cached_location: None
            },
            &fields(json!({"location":"bad.host"})),
            "project",
            "model"
        )
        .is_err()
    );
}

#[test]
fn token_count_prefers_the_explicit_caches_region_except_in_express_mode() {
    let options = fields(json!({"vertex_model_locations":{"sample-model":"us"}}));
    let body = json!({"cachedContent":"cachedContents/short", "generateContentRequest":{"cachedContent":"projects/fixture/locations/europe-west1/cachedContents/item"}});
    let publisher = Publisher::Google {
        action: Action::Count,
        cached_location: super::super::gemini_request::cached_location(&body),
    };
    assert_eq!(
        endpoint(publisher, &options, "fixture", "sample-model")
            .unwrap()
            .as_str(),
        "https://europe-west1-aiplatform.googleapis.com/v1/projects/fixture/locations/europe-west1/publishers/google/models/sample-model:countTokens"
    );
    assert_eq!(
        endpoint(publisher, &options, "", "sample-model")
            .unwrap()
            .as_str(),
        "https://aiplatform.googleapis.com/v1/publishers/google/models/sample-model:countTokens"
    );
}

#[test]
fn key_formats_and_claims_use_the_fixed_google_audience() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use jsonwebtoken::{DecodingKey, Validation, decode, decode_header};
    use rsa::{
        RsaPrivateKey,
        pkcs1::EncodeRsaPrivateKey,
        pkcs8::{EncodePrivateKey, LineEnding},
        traits::PublicKeyParts,
    };
    let rsa = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let public = DecodingKey::from_rsa_components(
        &URL_SAFE_NO_PAD.encode(rsa.n().to_bytes_be()),
        &URL_SAFE_NO_PAD.encode(rsa.e().to_bytes_be()),
    )
    .unwrap();
    for (field, pem, string) in [
        (
            "service_account_json",
            rsa.to_pkcs8_pem(LineEnding::LF).unwrap(),
            true,
        ),
        (
            "service_account",
            rsa.to_pkcs1_pem(LineEnding::LF).unwrap(),
            false,
        ),
    ] {
        let mut raw = json!({"private_key":pem.as_str(),"client_email":"fixture@example.test","project_id":"fixture","private_key_id":"fixture-id","token_uri":"https://unused.example.test"});
        if string {
            raw = Value::String(raw.to_string());
        }
        let key = ServiceKey::read(&fields(json!({(field):raw}))).unwrap();
        let assertion = key.assertion().unwrap();
        let header = decode_header(&assertion).unwrap();
        assert_eq!(header.alg, Algorithm::RS256);
        assert_eq!(header.kid.as_deref(), Some("fixture-id"));
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[TOKEN_URL]);
        let claims = decode::<Value>(&assertion, &public, &validation)
            .unwrap()
            .claims;
        assert_eq!(claims["iss"], "fixture@example.test");
        assert_eq!(
            claims["scope"],
            "https://www.googleapis.com/auth/cloud-platform"
        );
        assert_eq!(
            claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap(),
            3600
        );
    }
}

#[test]
fn anthropic_uses_project_endpoint_with_region_and_dated_model() {
    let opts = fields(json!({"location":"eu","base_url":"https://unused.example.test"}));
    let url = endpoint(
        Publisher::Anthropic,
        &opts,
        "fixture/project",
        "claude-sonnet-4-5@20250929",
    )
    .unwrap();
    assert_eq!(
        url.as_str(),
        "https://aiplatform.eu.rep.googleapis.com/v1/projects/fixture%2Fproject/locations/eu/publishers/anthropic/models/claude-sonnet-4-5@20250929:streamRawPredict"
    );
    assert!(endpoint(Publisher::Anthropic, &opts, "", "model").is_err());
}
