use super::super::{codex_adapter, text_usage};
use super::*;
use crate::personal_keys::gateway::tariff::Limits;
use axum::{Router, routing::post};
use serde_json::json;

#[tokio::test]
async fn oauth_sse_round_trip_uses_plain_original_and_one_terminal_meter() {
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = server.local_addr().unwrap();
    let app = Router::new().route("/responses", post(|headers: HeaderMap, bytes: Bytes| async move {
        assert_eq!(headers[header::CONTENT_ENCODING], "zstd");
        assert_eq!(headers[header::ACCEPT], "text/event-stream");
        assert!(!headers.contains_key("cookie"));
        assert!(!headers.contains_key("x-api-key"));
        let wire: Value = serde_json::from_slice(&zstd::stream::decode_all(bytes.as_ref()).unwrap()).unwrap();
        assert_eq!(wire["input"][0]["content"][0]["text"], "synthetic");
        assert_eq!(wire["store"], false);
        assert_eq!(wire["stream"], true);
        assert!(wire.get("max_output_tokens").is_none());
        let data = concat!(
            "event: response.created\r\ndata: {\"response\":{\"id\":\"resp_fixture\",\"output\":[]}}\r\n\r\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n",
            "event: response.completed\ndata: {\"response\":{\"id\":\"resp_fixture\",\"status\":\"completed\",",
            "\"usage\":{\"input_tokens\":10,\"output_tokens\":4,\"reasoning_tokens\":2,",
            "\"input_tokens_details\":{\"cached_tokens\":3},\"total_tokens\":14}}}\n\n",
            "data: [DONE]\n\n"
        );
        ([(header::CONTENT_TYPE, "text/event-stream")], data)
    }));
    let task = tokio::spawn(async move { axum::serve(server, app).await.unwrap() });
    let original =
        json!({"model":"fixture","input":"synthetic","stream":false,"max_output_tokens":1});
    let mut body = original.as_object().unwrap().clone();
    codex_adapter::http_body(&mut body, false, false, false);
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_static("text/event-stream"),
    );
    // Only the encoder sees the provider URL. HTTP traffic stays on the ephemeral loopback port.
    let url = "https://chatgpt.com/backend-api/codex/responses"
        .parse()
        .unwrap();
    let bytes = codex_adapter::encode(
        &url,
        &mut headers,
        serde_json::to_vec(&body).unwrap().into(),
    )
    .await
    .unwrap();
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("http://{addr}/responses"))
        .headers(headers)
        .body(bytes)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .unwrap();
    let mut stream = Events::from_response(response, Default::default(), false, Default::default());
    let first: Value =
        serde_json::from_str(&stream.next().await.ok().expect("synthetic SSE event")).unwrap();
    assert_eq!(first["type"], "response.created");
    assert!(unbilled_prelude("response.created", &first));
    let delta: Value =
        serde_json::from_str(&stream.next().await.ok().expect("synthetic SSE event")).unwrap();
    assert_eq!(delta["delta"], "ok");
    assert!(!unbilled_prelude("response.output_text.delta", &delta));
    let end: Value =
        serde_json::from_str(&stream.next().await.ok().expect("synthetic SSE event")).unwrap();
    assert_eq!(end["type"], "response.completed");
    let limits = Limits {
        input: 100,
        output: 100,
        context: None,
    };
    let meter = text_usage::parse(&end["response"]["usage"], limits, limits.output).unwrap();
    assert_eq!((meter.input, meter.cached, meter.output), (7, 3, 4));
    assert_eq!(meter.input + meter.cached + meter.output, 14);
    assert!(stream.next().await.is_err());
    assert!(stream.ended);
    assert_eq!(original["max_output_tokens"], 1);
    assert_eq!(original["stream"], false);
    task.abort();
}
