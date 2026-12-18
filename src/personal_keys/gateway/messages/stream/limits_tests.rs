use super::*;
use crate::gemini_config::SseLimits;
use futures_util::{FutureExt, StreamExt};

#[test]
fn events_enforce_wire_bytes_lines_and_unterminated_fragments() {
    let limits = serde_yaml_ng::from_str::<SseLimits>(
        "max_line_size: 16\nsse_event_max_bytes: 12\nsse_event_max_lines: 2",
    )
    .unwrap();
    let mut event = EventBuffer::new(limits);
    for part in [b"data: x\r".as_slice(), b"\n", b":a\n", b"\r"] {
        assert!(event.push(part).unwrap().is_none());
    }
    assert_eq!(event.push(b"\n").unwrap().unwrap(), b"data: x\r\n:a\n\r\n");
    event.push(b":a\n").unwrap();
    event.push(b":b\n").unwrap();
    assert!(event.push(b":c\n").is_err());
    let mut event = EventBuffer::new(limits);
    event.push(b"12345678").unwrap();
    assert!(event.push(b"abcde").is_err());
    let mut event = EventBuffer::new(limits);
    event.push(b"data: [DONE]").unwrap();
    assert_eq!(event.finish().unwrap(), b"data: [DONE]");
    let mut event = EventBuffer::new(limits);
    event.push(b":1\n").unwrap();
    event.push(b":2\n").unwrap();
    event.push(b"x").unwrap();
    assert!(event.finish().is_err());
    let limits = serde_yaml_ng::from_str("max_line_size: 8\nsse_event_max_bytes: 100").unwrap();
    let mut event = EventBuffer::new(limits);
    event.push(b"12345678").unwrap();
    assert!(event.push(b"9").is_err());
}

#[tokio::test]
async fn queued_bytes_apply_backpressure_until_read_or_disconnect() {
    let (head, received) = oneshot::channel();
    let mut head = Some(head);
    let mut output = Output::new(StatusCode::OK, HeaderMap::new(), &mut head, 64);
    output.send(vec![1; 48], false).await;
    let mut body = received.await.unwrap().into_body().into_data_stream();
    let mut second = Box::pin(output.send(vec![2; 32], false));
    assert!(second.as_mut().now_or_never().is_none());
    assert_eq!(body.next().await.unwrap().unwrap().len(), 48);
    second.await;
    let mut large = Box::pin(output.send(vec![3; 1024], false));
    assert!(large.as_mut().now_or_never().is_none());
    assert_eq!(body.next().await.unwrap().unwrap().len(), 32);
    large.await;
    let mut small = Box::pin(output.send(vec![4], false));
    assert!(small.as_mut().now_or_never().is_none());
    drop(body);
    tokio::time::timeout(Duration::from_secs(1), small)
        .await
        .unwrap();
    assert!(!output.connected());
}
