use super::*;
use serde_json::json;
use std::time::{Duration, UNIX_EPOCH};
fn fields(credentials: Value) -> PrivateFields {
    serde_json::from_value(json!({"credentials":credentials})).unwrap()
}

#[test]
fn model_mapping_and_region_follow_account_configuration() {
    let fields = fields(json!({"aws_region":"ap-northeast-1","model_mapping":{
        "alias-*":"claude-opus-4-6","alias-exact":"us.anthropic.explicit-v1:0"
    },"base_url":"https://unused.example.test"}));
    for (input, expected) in [
        ("alias-one", "jp.anthropic.claude-opus-4-6-v1"),
        ("alias-exact", "jp.anthropic.explicit-v1:0"),
        ("claude-opus-4-6", "claude-opus-4-6"),
        ("", "claude-sonnet-4-6"),
        ("global.anthropic.example", "jp.anthropic.example"),
        (
            "arn:aws:bedrock:fixture/profile",
            "arn:aws:bedrock:fixture/profile",
        ),
    ] {
        let req = build(&fields, input).unwrap();
        assert_eq!(req.model, expected);
        assert_eq!(
            req.url.host_str(),
            Some("bedrock-runtime.ap-northeast-1.amazonaws.com")
        );
        assert_eq!(req.url.query(), None);
        assert!(!req.url.path().contains(':'));
        assert_eq!(req.payload["max_tokens"], 256);
        assert!(req.payload.get("model").is_none() && req.payload.get("stream").is_none());
    }
    let mut global = fields;
    global
        .credentials
        .insert("aws_force_global".into(), json!("true"));
    let req = build(&global, "alias-exact").unwrap();
    assert_eq!(req.model, "global.anthropic.explicit-v1:0");
    assert_eq!(
        req.url.path(),
        "/model/global.anthropic.explicit-v1%3A0/invoke"
    );
    let arn = "arn:aws:bedrock:us-east-1::foundation-model/anthropic.claude-opus-4-6-v1";
    let req = build(&global, arn).unwrap();
    assert_eq!(req.model, arn);
    assert_eq!(
        req.url.path(),
        "/model/arn%3Aaws%3Abedrock%3Aus-east-1%3A%3Afoundation-model%2Fanthropic.claude-opus-4-6-v1/invoke"
    );
    for region in ["bad.host", "x/y", "foo@other", "x:443", ""] {
        global
            .credentials
            .insert("aws_region".into(), region.into());
        assert_eq!(build(&global, "alias-one").is_ok(), region.is_empty());
    }
}

#[test]
fn aws_headers_bind_the_request_to_its_body_region_and_session() {
    let mut fields = fields(
        json!({"aws_access_key_id":"fixture-id","aws_secret_access_key":"fixture-secret","aws_session_token":"fixture-session","aws_region":"eu-west-1"}),
    );
    let req = build(&fields, "us.anthropic.example:0").unwrap();
    let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let sign = |fields: &PrivateFields, body: &str| {
        let mut headers = req.headers.clone();
        authorize(&fields.credentials, &req.url, body, now, &mut headers).unwrap();
        headers
    };
    let body = req.payload.to_string();
    let signed = sign(&fields, &body);
    let auth = signed["authorization"].to_str().unwrap();
    assert!(auth.starts_with(
        "AWS4-HMAC-SHA256 Credential=fixture-id/20231114/eu-west-1/bedrock/aws4_request,"
    ));
    assert_eq!(signed["x-amz-date"], "20231114T221320Z");
    assert!(
        signed["authorization"].is_sensitive() && signed["x-amz-security-token"].is_sensitive()
    );
    assert_eq!(signed["x-amz-security-token"], "fixture-session");
    assert!(auth.contains("content-length;content-type;host;x-amz-date;x-amz-security-token"));
    assert!(signed["authorization"] != sign(&fields, "{}")["authorization"]);
    fields.credentials.remove("aws_session_token");
    assert!(!sign(&fields, &body).contains_key("x-amz-security-token"));
    fields
        .credentials
        .insert("auth_mode".into(), "apikey".into());
    fields
        .credentials
        .insert("api_key".into(), "fixture-bearer".into());
    let signed = sign(&fields, &body);
    assert_eq!(signed["authorization"], "Bearer fixture-bearer");
    assert!(!signed.contains_key("x-amz-date"));
}

#[test]
fn invoke_reads_only_first_text_but_validates_the_entire_content_array() {
    for (body, expected) in [
        (
            json!({"content":[{"text":"first"},{"text":"second"}]}),
            Ok("first"),
        ),
        (Value::Null, Ok("(empty response)")),
        (
            json!({"content":[null,{"text":"second"}]}),
            Ok("(empty response)"),
        ),
        (json!({"content":null}), Ok("(empty response)")),
        (
            json!({"content":[{"text":"first"},{"text":3}]}),
            Err("Invalid Bedrock response"),
        ),
        (json!([]), Err("Invalid Bedrock response")),
    ] {
        assert_eq!(preview(&body), expected);
    }
}
