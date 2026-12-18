//! A queued streaming call commits HTTP headers only when its first ping is due.
use axum::{
    body::{Body, Bytes, to_bytes},
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::{
    future::Future,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::sync::mpsc;

#[derive(Clone, Copy)]
pub(in crate::personal_keys::gateway) enum Wire {
    Messages,
    Chat,
    Responses,
}
#[derive(Clone)]
struct Context {
    ticks: mpsc::Sender<()>,
    model: Arc<OnceLock<String>>,
    period: Duration,
}
tokio::task_local! {static WAIT:Context;}
pub(in crate::personal_keys::gateway) fn streaming(model: &str) {
    let _ = WAIT.try_with(|ctx| {
        ctx.model.get_or_init(|| model.to_owned());
    });
}

pub(in crate::personal_keys::gateway) async fn ping_while<F: Future>(work: F) -> F::Output {
    let ctx = WAIT.try_with(Clone::clone).ok();
    let Some(ctx) = ctx.filter(|ctx| ctx.model.get().is_some() && !ctx.period.is_zero()) else {
        return work.await;
    };
    let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + ctx.period, ctx.period);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tokio::pin!(work);
    loop {
        tokio::select! {biased;
            output=&mut work=>return output,
            _=ticks.tick()=>{let _=ctx.ticks.try_send(());}
        }
    }
}
pub(in crate::personal_keys::gateway) fn inherit<F: Future>(
    task: F,
) -> impl Future<Output = F::Output> {
    let access = crate::settings::ops::system_logs::access::Context::current();
    let task = access.run(task);
    let context = WAIT.try_with(Clone::clone).ok();
    async move {
        match context {
            Some(ctx) => WAIT.scope(ctx, task).await,
            None => task.await,
        }
    }
}
impl Wire {
    fn ping(self) -> Bytes {
        Bytes::from_static(match self {
            Self::Messages => b"data: {\"type\": \"ping\"}\n\n",
            _ => b":\n\n",
        })
    }
    async fn error(self, res: Response, model: &str) -> Bytes {
        let raw = to_bytes(res.into_body(), 512 * 1024)
            .await
            .unwrap_or_default();
        let body = serde_json::from_slice::<Value>(&raw).unwrap_or_default();
        let error = body.get("error").unwrap_or(&body);
        let kind = error["type"].as_str().unwrap_or("api_error");
        let code = error["code"].as_str();
        let message = error["message"]
            .as_str()
            .unwrap_or("Upstream request failed");
        let mut detail = json!({"type":kind,"message":message});
        if let Some(code) = code {
            detail["code"] = json!(code);
        }
        match self {
            Self::Messages => {
                format!("data: {}\n\n", json!({"type":"error","error":detail})).into()
            }
            Self::Chat => format!("event: error\ndata: {}\n\n", json!({"error":detail})).into(),
            Self::Responses => {
                let code = code.unwrap_or(match kind {
                    "rate_limit_error" => "rate_limit_exceeded",
                    "invalid_request_error" => "invalid_request",
                    "permission_error" => "permission_denied",
                    "authentication_error" => "authentication_failed",
                    "api_error" | "" => "server_error",
                    other => other,
                });
                let created =
                    chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp();
                let failed = json!({"type":"response.failed","response":{"id":format!("resp_{}",uuid::Uuid::now_v7().simple()),"object":"response","created_at":created,"model":model,"status":"failed","output":[],"error":{"code":code,"message":message}}});
                format!("event: response.failed\ndata: {failed}\n\n").into()
            }
        }
    }
}

pub(in crate::personal_keys::gateway) async fn respond<F>(
    wire: Wire,
    period: Duration,
    request: F,
) -> Response
where
    F: Future<Output = Response> + Send + 'static,
{
    if period.is_zero() {
        return request.await;
    }
    let (ticks, mut pings) = mpsc::channel(1);
    let model = Arc::new(OnceLock::new());
    let ctx = Context {
        ticks,
        period,
        model: model.clone(),
    };
    let access = crate::settings::ops::system_logs::access::Context::current();
    let mut result = Box::pin(access.run(WAIT.scope(ctx, request)));
    tokio::select! {biased;
        res=&mut result=>return res,
        _=pings.recv()=>()
    }
    let (output, rx) = mpsc::channel(1);
    // The first ping has already determined the response's status and content type.
    output
        .try_send(Ok(wire.ping()))
        .expect("empty response channel");
    tokio::spawn(async move {
        let response = loop {
            tokio::select! {biased;
                _=output.closed()=>return,
                res=&mut result=>break res,
                Some(())=pings.recv()=>{let _=output.try_send(Ok(wire.ping()));}
            }
        };
        if !response.status().is_success() {
            let frame = wire
                .error(response, model.get().map_or("", String::as_str))
                .await;
            let _ = output.send(Ok(frame)).await;
            return;
        }
        let mut body = response.into_body().into_data_stream();
        loop {
            let frame = tokio::select! {biased;
                _=output.closed()=>return,
                frame=body.next()=>frame
            };
            let Some(frame) = frame else { return };
            if output.send(frame).await.is_err() {
                return;
            }
        }
    });
    let chunks = stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|frame| (frame, rx))
    });
    (
        [
            ("content-type", "text/event-stream"),
            ("cache-control", "no-cache"),
            ("connection", "keep-alive"),
            ("x-accel-buffering", "no"),
        ],
        Body::from_stream(chunks),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, http::StatusCode};

    #[tokio::test(start_paused = true)]
    async fn queued_timeout_after_ping_keeps_the_client_wire_format() {
        for (wire, prefix) in [
            (Wire::Messages, "data: {"),
            (Wire::Chat, "event: error\n"),
            (Wire::Responses, "event: response.failed\n"),
        ] {
            let response = respond(wire, Duration::from_secs(1), async {
                streaming("fixture-model");
                ping_while(tokio::time::sleep(Duration::from_millis(1500))).await;
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({"error":{"type":"rate_limit_error","message":"queue timeout"}})),
                )
                    .into_response()
            })
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
            let tail = bytes.strip_prefix(wire.ping().as_ref()).unwrap();
            assert!(tail.starts_with(prefix.as_bytes()));
            assert!(std::str::from_utf8(tail).unwrap().contains("queue timeout"));
        }
    }
}
