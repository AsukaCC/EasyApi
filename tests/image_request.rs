use axum::body::Bytes;
use easyapi::image_request::{
    Capability, Endpoint, ImageRequest,
    output::{ImageOutput, Source, Tier},
};
use futures_util::stream;
use serde_json::{Value, json};

#[tokio::test]
async fn edits_rewrite_text_models_and_keep_each_upload_and_header() {
    let mut body = Vec::new();
    let raw = [0xff, 0, 13, 10, 45, 45, 98, 0, 0xfc];
    for (name, filename, data) in [
        ("model", "", &b"public-alias"[..]),
        ("image[0]", "input.bin", raw.as_slice()),
        ("mask", "mask.png", &b"mask-fixture"[..]),
        ("markup", "markup.png", &b"markup-fixture"[..]),
        ("model", "model.bin", &b"file named model"[..]),
        ("model", "", &b"second-alias"[..]),
        ("custom", "", &b"unmodified"[..]),
    ] {
        let file = if filename.is_empty() {
            String::new()
        } else {
            format!("; filename=\"{filename}\"")
        };
        body.extend_from_slice(format!("--fixture\r\nContent-Disposition: form-data; name=\"{name}\"{file}\r\nX-Part: fixture\r\n\r\n").as_bytes());
        body.extend_from_slice(data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(b"--fixture--\r\n");
    let req = ImageRequest::read(
        Endpoint::Edits,
        "multipart/form-data; boundary=\"fixture\"",
        body.into(),
    )
    .await
    .unwrap();
    assert_eq!(req.model, "second-alias");
    assert_eq!(req.capability("gpt-image-1").unwrap(), Capability::Native);
    let wire = req.into_wire("gpt-image-1").unwrap();
    let boundary = multer::parse_boundary(wire.content_type).unwrap();
    let mut form = multer::Multipart::new(
        stream::once(async { Ok::<_, std::io::Error>(wire.bytes) }),
        boundary,
    );
    for expected in [
        &b"gpt-image-1"[..],
        &raw[..],
        b"mask-fixture",
        b"markup-fixture",
        b"file named model",
        b"gpt-image-1",
        b"unmodified",
    ] {
        let part = form.next_field().await.unwrap().unwrap();
        assert_eq!(part.headers()["x-part"], "fixture");
        assert_eq!(part.bytes().await.unwrap().as_ref(), expected);
    }
    assert!(form.next_field().await.unwrap().is_none());
}

#[tokio::test]
async fn generation_and_reference_edits_preserve_the_client_json() {
    let make = async |kind, body: Value| {
        ImageRequest::read(kind, "application/json", Bytes::from(body.to_string())).await
    };
    let simple = make(Endpoint::Generations, json!({"prompt":"fixture"}))
        .await
        .unwrap();
    assert_eq!(simple.model, "gpt-image-2");
    assert_eq!(simple.capability("gpt-image-2"), Ok(Capability::Basic));
    let direct = json!({"model":"public","size":"3840x2160","n":2,"images":[{"image_url":"https://example.invalid/image"}],"mask":null,"svg":{"reasoning":{"effort":"low"}}});
    let req = make(Endpoint::Edits, direct.clone()).await.unwrap();
    assert_eq!(req.count, 2);
    assert_eq!(req.capability("gemini-test-image"), Ok(Capability::ApiKey));
    let mut expected = direct;
    expected["model"] = "gemini-test-image".into();
    let wire = req.into_wire("gemini-test-image").unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&wire.bytes).unwrap(),
        expected
    );
    for (body, message) in [
        (json!({"images":[]}), "images[].image_url is required"),
        (
            json!({"images":[{"file_id":"example"}]}),
            "images[].file_id is not supported (use images[].image_url instead)",
        ),
        (json!({"stream":"true"}), "invalid stream field type"),
        (
            json!({"frame_count":1.5}),
            "invalid frame_count field value",
        ),
        (
            json!({"markup":{"file_id":"example"}}),
            "markup.file_id is not supported (use markup.image_url instead)",
        ),
        (json!({"n":0}), "n must be greater than 0"),
    ] {
        assert_eq!(
            make(Endpoint::Edits, body).await.err().as_deref(),
            Some(message)
        );
    }
}

#[test]
fn completed_outputs_determine_count_and_tier_before_request_fallback() {
    let image = json!({"type":"image_generation_call","result":"first","id":"id1"});
    let reply = json!({"data":[{"b64_json":"first","size":"4096x4096"}],"output":[image],"response":{"output":[
        {"type":"image_generation_call","id":"id1","result":"first","size":"1672x941"},
        {"b64_json":"second","size":"1024x1024"},{"b64_json":"second","size":"4K"},
        {"result":"partial","partial_image_index":0}
    ]}});
    let output = ImageOutput::from_json(&reply, 3, "3840x2160", true);
    assert_eq!(
        (output.count, output.tier, output.source),
        (2, Tier::Two, Source::Output)
    );
    assert_eq!(output.output_size.as_deref(), Some("1672x941"));
    assert_eq!(
        output.breakdown.into_iter().collect::<Vec<_>>(),
        [(Tier::One, 1), (Tier::Two, 1)]
    );
    let fallback = ImageOutput::from_json(&json!({}), 3, "", true);
    assert_eq!(
        (fallback.count, fallback.tier, fallback.source),
        (1, Tier::Two, Source::Default)
    );
    let fallback = ImageOutput::from_json(&json!({}), 3, "4096x1024", false);
    assert_eq!(
        (fallback.count, fallback.tier, fallback.source),
        (3, Tier::Four, Source::Input)
    );
}
