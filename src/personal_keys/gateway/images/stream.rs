use super::{repo::Receipt, *};
use crate::personal_keys::gateway::messages::stream::{Output, framing::EventBuffer};
use crate::personal_keys::gateway::responses_ws::http::rejection::Rejection;
use crate::settings::ops::system_logs::access::{Context, timings};
use axum::http::HeaderMap;
use std::sync::Arc;
use tokio::time::{Instant as Clock, sleep_until};

mod decoder;
mod direct;
mod evidence;
pub(super) use direct::Direct;
use evidence::Evidence;

pub(super) struct Task {
    pub receipt: Arc<Receipt>,
    pub gateway: Gateway,
    pub observer: Attempt,
    pub account: Account,
    pub start: Instant,
    pub size: String,
    pub bridge: Option<bridge::Stream>,
    pub direct: Option<Direct>,
    pub key: Option<zeroize::Zeroizing<String>>,
    pub trace: repo::SourceReceipt,
    pub disconnected: Option<Clock>,
}

enum End {
    Eof,
    Transport(Option<bridge::Failure>),
    Truncated,
    Missing(bridge::Missing),
    Invalid,
    Limit,
    Idle,
    Drain,
}

// A typed Images 5xx invalidates this attempt even when an earlier frame
// contained a completed image. Transport interruptions can still have billable output.
fn meterable_result(clean: bool, count: u64, failure: Option<&bridge::Failure>) -> bool {
    (clean || count > 0) && !failure.is_some_and(bridge::Failure::server_error)
}

struct Delivery<'a> {
    bridge: Option<bridge::Stream>,
    direct: Option<&'a Direct>,
    failure: Option<bridge::Failure>,
    decoder: decoder::Decoder,
    evidence: Evidence,
    limit: usize,
}

impl Delivery<'_> {
    async fn frame(
        &mut self,
        bytes: Vec<u8>,
        output: &mut Output<'_>,
    ) -> std::result::Result<bool, ()> {
        if let Some(state) = self.bridge.as_mut() {
            let mut documents = Vec::new();
            self.decoder.frame(&bytes, 0, |doc| {
                if let Some(doc) = doc {
                    documents.push(doc);
                }
                Ok(())
            })?;
            let mut wrote = false;
            for doc in documents {
                if let Some(preview) = state.event(doc)?
                    && output.connected()
                {
                    bridge::Stream::send(output, &preview).await;
                    wrote = true;
                }
            }
            wrote |= state.done;
            state.flush(output).await;
            return state.failure.is_none().then_some(wrote).ok_or(());
        }
        let mut transformed = Vec::new();
        let result = self.decoder.frame(&bytes, self.limit, |doc| {
            if let Some(direct) = self.direct {
                let doc = doc.ok_or(())?;
                if let Some(failure) = bridge::Failure::event(&doc) {
                    self.failure = Some(failure);
                    return Err(());
                }
                direct.event(
                    doc,
                    &mut self.evidence,
                    output.connected().then_some(&mut transformed),
                )
            } else {
                if let Some(doc) = doc {
                    self.evidence.observe(&doc, false, false);
                }
                Ok(())
            }
        });
        let wire = if self.direct.is_some() {
            transformed
        } else {
            bytes
        };
        let wrote = output.connected() && !wire.is_empty();
        if wrote {
            output.send(wire, false).await;
        }
        result.map(|()| wrote)
    }

    async fn eof(&mut self, output: &mut Output<'_>) -> std::result::Result<(), ()> {
        if let Some(state) = self.bridge.as_mut() {
            state.finish(bridge::Missing::UnexpectedEof);
            state.flush(output).await;
            return state.failure.is_none().then_some(()).ok_or(());
        }
        if let Some(parsed) = self.decoder.fallback() {
            if let Some(direct) = self.direct {
                let doc = parsed.map_err(|_| {
                    self.failure = Some(bridge::Failure::bad_response(
                        "invalid Images API JSON response",
                    ));
                })?;
                if let Some(failure) = bridge::Failure::native_error(&doc) {
                    self.failure = Some(failure);
                    return Err(());
                }
                let events = Direct::completions(doc).inspect_err(|()| {
                    self.failure = Some(bridge::Failure::bad_response(
                        "Images API returned no image output",
                    ))
                })?;
                for event in events {
                    let mut wire = Vec::new();
                    direct.event(
                        event,
                        &mut self.evidence,
                        output.connected().then_some(&mut wire),
                    )?;
                    if !wire.is_empty() {
                        output.send(wire, false).await;
                    }
                }
            } else if let Ok(doc) = parsed {
                self.evidence.observe(&doc, true, false);
            }
        }
        Ok(())
    }
}

impl Task {
    pub async fn start(
        self,
        response: reqwest::Response,
        headers: HeaderMap,
        slots: impl Send + 'static,
        watcher: tokio::sync::watch::Sender<()>,
    ) -> Result<Reply> {
        let (sender, head) = tokio::sync::oneshot::channel();
        let content_type = headers[header::CONTENT_TYPE].clone();
        let ctx = Context::current();
        let worker = tokio::spawn(ctx.run(async move {
            let _slots = slots;
            let mut sender = Some(sender);
            let mut output = Output::new(
                response.status(),
                headers,
                &mut sender,
                self.gateway.store.8.sse_limits.queue(),
            );
            if self.key.is_none() {
                output.open();
            }
            self.run(response, &mut output, watcher).await
        }));
        let Ok(mut response) = head.await else {
            return worker
                .await
                .map_err(|_| Error::storage())?
                .map(Reply::Rejected)
                .ok_or_else(Error::storage);
        };
        response
            .headers_mut()
            .insert(header::CONTENT_TYPE, content_type);
        Ok(Reply::Stream(response))
    }

    async fn run(
        self,
        mut response: reqwest::Response,
        output: &mut Output<'_>,
        watcher: tokio::sync::watch::Sender<()>,
    ) -> Option<Rejection> {
        let config = &self.gateway.store.8;
        let timing = config.stream_timing;
        let idle = Duration::from_secs(timing.image_stream_data_interval_timeout);
        let keepalive = Duration::from_secs(timing.image_stream_keepalive_interval);
        let drain = if idle.is_zero() {
            Duration::from_secs(900)
        } else {
            idle
        };
        let mut disconnected = self.disconnected;
        let mut last_read = Clock::now();
        let mut last_write = last_read;
        let mut frame = EventBuffer::new(config.sse_limits);
        let mut delivery = Delivery {
            bridge: self.bridge,
            direct: self.direct.as_ref(),
            failure: None,
            evidence: Evidence::default(),
            decoder: Default::default(),
            limit: config.response_read_limit(),
        };
        let mut first = None;
        let end = 'read: loop {
            if disconnected.is_none() && !output.connected() {
                disconnected = Some(Clock::now())
            }
            // Keep the drain deadline fixed even if the upstream sends more previews.
            let cutoff = disconnected.unwrap_or(last_read) + drain;
            let next = tokio::select! {
                biased;
                _ = sleep_until(cutoff), if disconnected.is_some() => break End::Drain,
                _ = sleep_until(last_read + idle), if !idle.is_zero() => break End::Idle,
                _ = watcher.closed(), if disconnected.is_none() && !output.started() => { disconnected = Some(Clock::now()); continue; }
                _ = output.closed(), if disconnected.is_none() => {
                    disconnected = Some(Clock::now());
                    continue;
                }
                _ = sleep_until(last_write + keepalive), if disconnected.is_none() && !keepalive.is_zero() => {
                    output.send(b":\n\n".to_vec(), false).await;
                    last_write = Clock::now();
                    continue;
                }
                item = response.chunk() => item,
            };
            let chunk = match next {
                Ok(Some(bytes)) => bytes,
                other => {
                    let Ok(bytes) = frame.finish() else {
                        break End::Limit;
                    };
                    if !bytes.is_empty() {
                        if first.is_none() {
                            first = Some(self.start.elapsed().as_millis() as i64);
                            timings::first_token();
                        }
                        if delivery.frame(bytes, output).await.is_err() {
                            break End::Invalid;
                        }
                    }
                    if delivery.bridge.as_ref().is_some_and(|s| s.done) {
                        break End::Eof;
                    }
                    if let Err(err) = other {
                        break End::Transport(
                            (self.key.is_some() && !err.is_timeout())
                                .then(|| bridge::Failure::read_error(Some(&err))),
                        );
                    }
                    if self.direct.is_some() && delivery.decoder.exceeded_limit() {
                        break End::Limit;
                    }
                    if delivery.eof(output).await.is_err() {
                        break End::Invalid;
                    }
                    break End::Eof;
                }
            };
            for part in chunk.split_inclusive(|&b| b == b'\n') {
                let result = frame.push(part);
                if part.ends_with(b"\n") {
                    last_read = Clock::now();
                    if first.is_none() {
                        first = Some(self.start.elapsed().as_millis() as i64);
                        timings::first_token();
                    }
                }
                match result {
                    Ok(Some(bytes)) => match delivery.frame(bytes, output).await {
                        Ok(_) if delivery.bridge.as_ref().is_some_and(|s| s.done) => {
                            break 'read End::Eof;
                        }
                        Ok(true) => last_write = Clock::now(),
                        Ok(false) => (),
                        Err(()) => break 'read End::Invalid,
                    },
                    Ok(None) => (),
                    Err(()) => break 'read End::Limit,
                }
            }
        };
        let upstream_headers = response.headers().clone();
        drop(response);
        let clean = matches!(end, End::Eof);
        let fallback = u64::from(clean && self.direct.is_none() && self.receipt.count_billing);
        let missing = delivery.bridge.as_ref().and_then(|s| s.missing);
        let failure = delivery
            .failure
            .or_else(|| delivery.bridge.as_mut()?.failure.take());
        let evidence = delivery.evidence;
        let (usage, image) = if let Some(state) = delivery.bridge {
            (
                state.usage,
                ImageOutput::from_completed_sizes(state.sizes, &self.size),
            )
        } else {
            (
                evidence.usage(),
                evidence.counter.finish(&self.size, fallback),
            )
        };
        let mut end = if let Some(message) = missing {
            End::Missing(message)
        } else if clean && self.direct.is_some() && image.count == 0 {
            End::Truncated
        } else {
            end
        };
        let clean = matches!(end, End::Eof);
        let definitive =
            failure.is_some() || matches!(end, End::Missing(bridge::Missing::EmptyCompletion));
        let before_output = !output.started() && image.count == 0;
        let failure = failure.or_else(|| {
            if !before_output || disconnected.is_some() || watcher.is_closed() {
                return None;
            }
            match &mut end {
                End::Transport(reason) => reason.take(),
                End::Truncated => Some(bridge::Failure::truncated()),
                End::Invalid if self.direct.is_some() => Some(bridge::Failure::read_error(None)),
                _ => None,
            }
        });
        let has_result = meterable_result(clean, image.count, failure.as_ref());
        let billable = has_result && usage.is_some();
        let rejection = match (failure, self.key.as_deref()) {
            (Some(failure), Some(key)) => Some(
                failure
                    .rejection(
                        &self.gateway,
                        &self.account,
                        key,
                        &upstream_headers,
                        before_output,
                        !billable,
                    )
                    .await,
            ),
            _ => None,
        };
        if let Some(rejection) = &rejection {
            self.observer.observe_rejection(
                &rejection.error,
                &self.account.id,
                self.account.platform,
                self.account.proxy.as_ref(),
                self.account.passthrough,
                self.trace.trace.as_deref(),
            );
        }
        // A transport failure cannot prove the upstream did no billable work.
        if definitive && !output.started() && !has_result && rejection.is_some() {
            return rejection;
        }
        if self.account.platform == "openai"
            && (billable || rejection.is_none() && disconnected.is_none() && output.connected())
        {
            self.gateway
                .ws
                .transient
                .report(
                    &self.gateway.store,
                    &self.account.id,
                    billable,
                    if billable { first } else { None },
                )
                .await;
        }
        let measured = if has_result {
            match usage {
                Some(usage) => {
                    self.receipt
                        .measure(
                            &self.gateway,
                            image,
                            usage,
                            first,
                            self.start.elapsed().as_millis() as i64,
                            self.trace,
                        )
                        .await
                }
                None => Err(upstream_error()),
            }
        } else if definitive {
            self.receipt.discard(&self.gateway).await
        } else {
            Ok(())
        };
        timings::forward_finished(has_result);
        if !clean || measured.is_err() {
            if !clean && rejection.is_none() {
                self.observer.transport_failure(&self.account);
            }
            let transport_error = upstream_error();
            let error = measured
                .as_ref()
                .err()
                .or_else(|| rejection.as_ref().map(|r| &r.error))
                .unwrap_or(&transport_error);
            self.observer.failed(&self.gateway.store, error).await;
        }
        if !output.connected() {
            return None;
        }
        let mut error = serde_json::json!({"type":"error","error":{"type":"upstream_error"}});
        if let Some(r) = rejection {
            error["error"] = r.error.responses_body()["error"].clone();
        } else {
            match end {
                End::Eof if measured.is_ok() => {
                    output.send(Vec::new(), true).await;
                    return None;
                }
                End::Limit => {
                    error["error"]["code"] = "response_too_large".into();
                    error["error"]["message"] =
                        "upstream image stream exceeded transport limits".into();
                }
                End::Idle => {
                    error["error"]["message"] =
                        format!("upstream image stream idle for {}s", idle.as_secs()).into()
                }
                End::Eof => error["error"]["message"] = "Failed to settle image usage".into(),
                End::Missing(reason) => error["error"]["message"] = reason.message().into(),
                End::Truncated | End::Invalid => {
                    error["error"]["message"] =
                        "Upstream image stream failed before completion".into()
                }
                End::Transport(_) | End::Drain if output.started() => return None,
                End::Transport(_) | End::Drain => {
                    error["error"]["message"] = "Upstream image stream disconnected".into()
                }
            }
        }
        output
            .send(
                format!("event: error\ndata: {error}\n\n").into_bytes(),
                true,
            )
            .await;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn partial_image_with_server_failure_is_excluded_from_usage() {
        let terminal = |kind: &str| {
            bridge::Failure::event(
                &json!({"type":"response.failed","response":{"error":{"type":kind}}}),
            )
            .unwrap()
        };
        let server = terminal("server_error");
        let policy = terminal("invalid_request_error");
        assert!(!meterable_result(false, 1, Some(&server)));
        assert!(meterable_result(false, 1, Some(&policy)));
        assert!(!meterable_result(false, 0, Some(&policy)));
        assert!(meterable_result(false, 1, None));
        assert!(!meterable_result(false, 0, None));
        assert!(meterable_result(true, 1, None));
    }
}
