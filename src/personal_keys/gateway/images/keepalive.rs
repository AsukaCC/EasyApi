//! Leading whitespace keeps a synchronous Images response valid JSON across retries.
use super::{ImageRequest, Result};
use axum::{
    body::Body,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, stream};
use std::{future::Future, time::Duration};
use tokio::{
    sync::oneshot,
    time::{Instant, MissedTickBehavior, interval_at},
};

pub(super) fn period(
    seconds: u64,
    request: &ImageRequest,
    headers: &HeaderMap,
    internal_task: bool,
) -> Option<Duration> {
    // The background queue consumes the actual upstream outcome to decide on a retry.
    // Native Codex clients also rely on the HTTP status to recognize an error.
    let native = headers
        .get("x-codex-image-turn-id")
        .is_some_and(|v| !v.as_bytes().is_empty());
    (seconds > 0
        && !request.stream
        && !request.grok
        && request.video.is_none()
        && !native
        && !internal_task)
        .then(|| Duration::from_secs(seconds))
}

pub(super) async fn respond(
    heartbeat: Option<(Duration, oneshot::Receiver<Instant>)>,
    work: impl Future<Output = Result<Response>> + Send + 'static,
) -> Result<Response> {
    let Some((period, admitted)) = heartbeat else {
        return work.await;
    };
    let mut work = Box::pin(work);
    let started = tokio::select! {
        biased;
        result = &mut work => return result,
        started = admitted => match started {
            Ok(started) => started,
            Err(_) => return work.await,
        }
    };
    let mut ticks = interval_at(started + period, period);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    tokio::select! {
        biased;
        result = &mut work => return result,
        _ = ticks.tick() => (),
    }

    // Polling the body drives only the heartbeats. Forwarding and settlement run in
    // the existing dispatch task. Dropping this stream releases its disconnect guard.
    let first = stream::once(std::future::ready(Body::from(" \n").into_data_stream()));
    let rest = stream::unfold(Some((work, ticks)), |state| async move {
        let (mut work, mut ticks) = state?;
        tokio::select! {
            biased;
            result = &mut work => {
                let response = result.unwrap_or_else(super::super::responses_ws::http::reply);
                Some((response.into_body().into_data_stream(), None))
            }
            _ = ticks.tick() => Some((Body::from(" \n").into_data_stream(), Some((work, ticks)))),
        }
    });
    Ok((
        [
            ("content-type", "application/json; charset=utf-8"),
            ("cache-control", "no-cache"),
            ("x-accel-buffering", "no"),
        ],
        Body::from_stream(first.chain(rest).flatten()),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::personal_keys::gateway::Error;
    use axum::{
        body::{Bytes, to_bytes},
        http::StatusCode,
    };
    use http_body_util::BodyExt;
    use serde_json::{Value, json};

    #[tokio::test(start_paused = true)]
    async fn admission_precedes_padding_and_a_late_error_ends_the_json_document() {
        let (start, admitted) = oneshot::channel();
        let (finish, done) = oneshot::channel::<()>();
        let mut head = tokio::spawn(respond(
            Some((Duration::from_secs(5), admitted)),
            async move {
                done.await.unwrap();
                Err(Error::new(
                    422,
                    "invalid_request_error",
                    "Unsupported option",
                ))
            },
        ));
        assert!(
            tokio::time::timeout(Duration::from_secs(30), &mut head)
                .await
                .is_err()
        );
        start.send(Instant::now()).unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(4), &mut head)
                .await
                .is_err()
        );
        let response = head.await.unwrap().map_err(|e| e.0).unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let mut body = response.into_body();
        let mut json_bytes = Vec::new();
        for _ in 0..2 {
            let frame = body.frame().await.unwrap().unwrap().into_data().unwrap();
            assert_eq!(frame.as_ref(), b" \n");
            json_bytes.extend_from_slice(&frame);
        }
        finish.send(()).unwrap();
        json_bytes.extend_from_slice(&to_bytes(body, 4096).await.unwrap());
        let value: Value = serde_json::from_slice(&json_bytes).unwrap();
        assert_eq!(
            value,
            json!({"error":{"type":"invalid_request_error","message":"Unsupported option"}})
        );
    }

    #[tokio::test(start_paused = true)]
    async fn fast_reply_and_client_disconnect_preserve_dispatch_lifetime() {
        let (start, admitted) = oneshot::channel();
        start.send(Instant::now()).unwrap();
        let response = respond(Some((Duration::from_secs(5), admitted)), async {
            Ok((
                StatusCode::BAD_REQUEST,
                [("x-request-id", "fixture")],
                "early",
            )
                .into_response())
        })
        .await
        .map_err(|e| e.0)
        .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(response.headers()["x-request-id"], "fixture");
        assert_eq!(to_bytes(response.into_body(), 32).await.unwrap(), "early");

        let (start, admitted) = oneshot::channel();
        let (watcher, waiting) = tokio::sync::watch::channel(());
        start.send(Instant::now()).unwrap();
        let response = respond(Some((Duration::from_secs(5), admitted)), async move {
            std::future::pending::<()>().await;
            drop(waiting);
            Ok(().into_response())
        })
        .await
        .map_err(|e| e.0)
        .unwrap();
        assert!(!watcher.is_closed());
        drop(response);
        assert!(watcher.is_closed());
    }

    #[tokio::test]
    async fn only_external_nonstream_openai_images_get_a_timer() {
        let mut request = ImageRequest::read(
            crate::image_request::Endpoint::Generations,
            "application/json",
            Bytes::from_static(br#"{"model":"gpt-image-1","prompt":"fixture"}"#),
        )
        .await
        .unwrap();
        let mut headers = HeaderMap::new();
        assert_eq!(period(0, &request, &headers, false), None);
        assert_eq!(period(5, &request, &headers, true), None);
        assert_eq!(
            period(5, &request, &headers, false),
            Some(Duration::from_secs(5))
        );
        headers.insert("x-codex-image-turn-id", "turn".parse().unwrap());
        assert_eq!(period(5, &request, &headers, false), None);
        headers.clear();
        request.stream = true;
        assert_eq!(period(5, &request, &headers, false), None);
        request.stream = false;
        request.grok = true;
        assert_eq!(period(5, &request, &headers, false), None);
    }
}
