use super::{Result, upstream};
use axum::{
    body::Body,
    http::{HeaderMap, StatusCode, header},
    response::Response,
};
use serde_json::Value;
use std::{io, time::Duration};
use tokio::sync::{mpsc, oneshot, watch};
pub(in crate::personal_keys::gateway) mod framing;
#[cfg(test)]
use framing::EventBuffer;
#[cfg(test)]
mod limits_tests;

struct Frame {
    bytes: Vec<u8>,
    last: bool,
    weight: usize,
}
// Keep the HTTP status mutable until the first event (including a keepalive).
struct PendingHead<'a> {
    head: &'a mut Option<oneshot::Sender<Response>>,
    headers: HeaderMap,
    input: mpsc::Receiver<Frame>,
    consumed: watch::Sender<usize>,
}
pub(in crate::personal_keys::gateway) struct Output<'a> {
    head: Option<PendingHead<'a>>,
    consumed: watch::Receiver<usize>,
    sent: usize,
    byte_limit: usize,
    frames: Option<mpsc::Sender<Frame>>,
    status: StatusCode,
    finished: bool,
    pub(in crate::personal_keys::gateway) business_output: bool,
}

impl<'a> Output<'a> {
    pub(in crate::personal_keys::gateway) fn new(
        status: StatusCode,
        headers: HeaderMap,
        head: &'a mut Option<oneshot::Sender<Response>>,
        byte_limit: usize,
    ) -> Self {
        let (frames, input) = mpsc::channel(16);
        let (ack, consumed) = watch::channel(0);
        Self {
            head: Some(PendingHead {
                head,
                headers,
                input,
                consumed: ack,
            }),
            byte_limit,
            consumed,
            sent: 0,
            frames: Some(frames),
            status,
            finished: false,
            business_output: false,
        }
    }
    pub(in crate::personal_keys::gateway) fn started(&self) -> bool {
        self.head.is_none()
    }
    pub(in crate::personal_keys::gateway) fn configure(
        &mut self,
        status: StatusCode,
        headers: HeaderMap,
    ) {
        if let Some(pending) = self.head.as_mut() {
            self.status = status;
            pending.headers = headers;
        }
    }
    pub(in crate::personal_keys::gateway) fn finished(&self) -> bool {
        self.finished
    }
    pub(in crate::personal_keys::gateway) fn status(&self) -> StatusCode {
        self.status
    }
    pub(in crate::personal_keys::gateway) async fn closed(&mut self) {
        if let Some(pending) = self.head.as_mut() {
            if let Some(head) = pending.head.as_mut() {
                head.closed().await;
            }
        } else if let Some(sender) = &self.frames {
            sender.closed().await;
        }
    }
    pub(in crate::personal_keys::gateway) fn connected(&self) -> bool {
        self.head
            .as_ref()
            .is_none_or(|p| p.head.as_ref().is_some_and(|h| !h.is_closed()))
            && self.frames.as_ref().is_some_and(|s| !s.is_closed())
    }
    pub(in crate::personal_keys::gateway) fn open(&mut self) {
        self.open_as(None);
    }
    pub(in crate::personal_keys::gateway) fn open_as(
        &mut self,
        content_type: Option<axum::http::HeaderValue>,
    ) {
        if let Some(pending) = self.head.take()
            && let Some(head) = pending.head.take()
        {
            let mut response = response(
                self.status,
                pending.headers,
                pending.input,
                pending.consumed,
            );
            if let Some(value) = content_type {
                response.headers_mut().insert(header::CONTENT_TYPE, value);
            }
            let _ = head.send(response);
        }
    }
    pub(in crate::personal_keys::gateway) async fn send(&mut self, bytes: Vec<u8>, last: bool) {
        self.business_output |= last
            || !bytes
                .split(|&b| b == b'\n')
                .all(|line| line.is_empty() || line.starts_with(b":"));
        self.finished |= last;
        self.open();
        let Some(sender) = &self.frames else { return };
        let weight = bytes.len().min(self.byte_limit);
        let queued = async {
            // Only this task enqueues. The body acknowledges bytes on dequeue.
            // Wrapping totals also work for streams longer than usize::MAX.
            self.consumed
                .wait_for(|read| self.sent.wrapping_sub(*read) <= self.byte_limit - weight)
                .await
                .map_err(|_| ())?;
            sender
                .send(Frame {
                    bytes,
                    last,
                    weight,
                })
                .await
                .map_err(|_| ())
        };
        if matches!(
            tokio::time::timeout(Duration::from_secs(30), queued).await,
            Ok(Ok(()))
        ) {
            self.sent = self.sent.wrapping_add(weight);
        } else {
            self.frames = None;
        }
    }
}

fn response(
    status: StatusCode,
    mut headers: HeaderMap,
    input: mpsc::Receiver<Frame>,
    consumed: watch::Sender<usize>,
) -> Response {
    headers.insert(header::CONTENT_TYPE, "text/event-stream".parse().unwrap());
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert("no-cache".parse().unwrap());
    headers.insert("x-accel-buffering", "no".parse().unwrap());
    let frames = futures_util::stream::unfold(Some((input, consumed)), |state| async move {
        let (mut rx, consumed) = state?;
        match rx.recv().await {
            Some(frame) => {
                consumed.send_modify(|n| *n = n.wrapping_add(frame.weight));
                Some((Ok(frame.bytes), (!frame.last).then_some((rx, consumed))))
            }
            None => Some((
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Incomplete message stream",
                )),
                None,
            )),
        }
    });
    let mut res = Response::new(Body::from_stream(frames));
    *res.status_mut() = status;
    *res.headers_mut() = headers;
    res
}

// A delta reports cumulative counters. Zeroes in subsequent events do not erase
// positive counts supplied in message_start or in an earlier delta.
pub(in crate::personal_keys::gateway) fn merge_usage(
    target: &mut Value,
    patch: &Value,
) -> Result<()> {
    if !target.is_null() && !target.is_object() {
        return Err(upstream());
    }
    for (key, value) in patch.as_object().ok_or_else(upstream)? {
        if key == "cache_creation" && value.is_object() {
            if target[key].is_null() {
                target[key] = serde_json::json!({});
            }
            merge_usage(&mut target[key], value)?;
        } else if value.as_u64() != Some(0) || target.get(key).is_none() {
            target[key] = value.clone();
        }
    }
    Ok(())
}
