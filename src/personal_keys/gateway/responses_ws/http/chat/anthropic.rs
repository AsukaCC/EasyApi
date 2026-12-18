use super::*;

impl Receipt<'_> {
    pub(in super::super) async fn anthropic(
        self,
        resp: reqwest::Response,
        call: &dispatch::Call,
        out: &mut Output<'_>,
        deadline: Option<tokio::time::Instant>,
        tools: &response_input::ToolNames,
    ) -> Result<Reply> {
        if call.inbound == Inbound::Messages && !call.streaming {
            return self.native_buffered(resp).await;
        }
        let mut projection = (call.streaming && call.inbound == Inbound::Responses).then(|| {
            responses::messages_stream::MessagesStream::new(
                call.reply_model(self.claim),
                tools,
                self.gateway.store.8.response_read_limit(),
            )
        });
        let result = self
            .read_anthropic(resp, call, out, deadline, tools, &mut projection)
            .await;
        if let Err(error) = &result
            && out.started()
            && !out.finished()
            && out.connected()
            && let Some(projection) = projection.as_mut()
        {
            out.send(projection.failure(error), true).await;
        }
        result
    }

    async fn native_buffered(mut self, mut resp: reqwest::Response) -> Result<Reply> {
        let status = resp.status();
        let mut headers = response_headers(
            resp.headers(),
            &self.gateway.store.8.response_headers,
            self.account,
        );
        headers
            .entry(header::CONTENT_TYPE)
            .or_insert(header::HeaderValue::from_static("application/json"));
        let bytes = tokio::time::timeout(
            Duration::from_secs(120),
            response::read(&mut resp, self.gateway.store.8.response_read_limit()),
        )
        .await
        .map_err(|_| upstream())??;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| upstream())?;
        let events = anthropic_chat::Events::buffered_message(&value)?;
        self.observed
            .anthropic(&value, |s| self.account.echoes_credential(s));
        let (_, tokens) = events.finish(false, model_limits(self.account)?, self.claim.max)?;
        let meter = paid::chat_meter(
            tokens,
            &self.account.model,
            self.observed,
            value["stop_reason"] != "max_tokens",
        );
        paid::persist(
            self.gateway,
            self.claim,
            meter,
            self.account,
            self.start,
            None,
            self.request_id.as_deref(),
        )
        .await?;
        Ok(Reply::Accepted((status, headers, bytes).into_response()))
    }

    async fn read_anthropic(
        mut self,
        mut resp: reqwest::Response,
        call: &dispatch::Call,
        out: &mut Output<'_>,
        deadline: Option<tokio::time::Instant>,
        tools: &response_input::ToolNames,
        projection: &mut Option<responses::messages_stream::MessagesStream<'_>>,
    ) -> Result<Reply> {
        let config = &self.gateway.store.8;
        let mut headers = response_headers(resp.headers(), &config.response_headers, self.account);
        strip_digests(&mut headers);
        headers.remove(header::CONTENT_LENGTH);
        headers.remove(header::CONTENT_ENCODING);
        let mut chunks = (call.streaming && call.inbound == Inbound::Chat).then(|| {
            chat_bridge::Chunks::new(
                call.reply_model(self.claim),
                call.original
                    .get("stream_options")
                    .is_some_and(|s| s["include_usage"] == true),
            )
        });
        if call.streaming {
            headers.insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("text/event-stream"),
            );
            headers.insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("no-cache"),
            );
            headers.insert("x-accel-buffering", header::HeaderValue::from_static("no"));
            out.configure(StatusCode::OK, std::mem::take(&mut headers));
        }
        let native = call.inbound == Inbound::Messages;
        let mut terminal_frame = None;
        let mut events = anthropic_chat::Events::default();
        let mut buffer = EventBuffer::new(config.sse_limits);
        let mut remaining = config.response_read_limit();
        let idle = config.stream_timing.stream_data_interval_timeout;
        'read: loop {
            let read = async {
                if idle == 0 {
                    return resp.chunk().await.map_err(|_| upstream());
                }
                tokio::time::timeout(Duration::from_secs(idle), resp.chunk())
                    .await
                    .map_err(|_| upstream())?
                    .map_err(|_| upstream())
            };
            let chunk = if let Some(at) = deadline.filter(|_| self.first_token.is_none()) {
                match tokio::time::timeout_at(at, read).await {
                    Ok(v) => v?,
                    Err(_) if native && out.started() => return Err(upstream()),
                    Err(_) => {
                        return Err(stream::first_output_timeout(self.gateway, self.account)
                            .await?
                            .error);
                    }
                }
            } else {
                read.await?
            };
            let eof = chunk.is_none();
            let chunk = chunk.unwrap_or_default();
            if !call.streaming {
                remaining = remaining.checked_sub(chunk.len()).ok_or_else(upstream)?;
            }
            let mut parts = chunk.split_inclusive(|b| *b == b'\n');
            loop {
                let frame = if let Some(part) = parts.next() {
                    let Some(frame) = buffer.push(part).map_err(|_| upstream())? else {
                        continue;
                    };
                    frame
                } else if eof {
                    std::mem::replace(&mut buffer, EventBuffer::new(config.sse_limits))
                        .finish()
                        .map_err(|_| upstream())?
                } else {
                    break;
                };
                if let Some(v) = event(&frame)? {
                    self.observed
                        .anthropic(&v, |s| self.account.echoes_credential(s));
                    let bytes = if native {
                        if v["type"] == "message_start"
                            && v["message"]["id"]
                                .as_str()
                                .is_none_or(|id| id.trim().is_empty())
                        {
                            return Err(upstream());
                        }
                        events.observe(&v)?;
                        if events.stopped {
                            terminal_frame = Some(frame);
                            break 'read;
                        }
                        frame
                    } else if call.streaming && call.inbound == Inbound::Responses {
                        events.observe(&v)?;
                        if !out.connected() {
                            *projection = None;
                        }
                        match projection.as_mut() {
                            Some(stream) => stream.accept(&v)?,
                            None => Vec::new(),
                        }
                    } else {
                        events.accept(&v, chunks.as_mut())?
                    };
                    if v["type"] != "ping" {
                        self.first_token.get_or_insert_with(|| {
                            if call.streaming {
                                super::timings::first_token();
                            }
                            self.start.elapsed().as_millis() as i64
                        });
                    }
                    if !bytes.is_empty() && out.connected() {
                        out.send(bytes, false).await;
                    }
                    if events.stopped {
                        break 'read;
                    }
                } else if native && !frame.is_empty() && out.connected() {
                    out.send(frame, false).await;
                }
                if eof {
                    break 'read;
                }
            }
        }
        if native && terminal_frame.is_none() {
            return Err(upstream());
        }
        if call.streaming && call.inbound == Inbound::Responses && !events.terminal() {
            return Err(Error::new(
                502,
                "stream_incomplete",
                "Upstream stream ended without a terminal event",
            ));
        }
        if call.inbound != Inbound::Chat && !events.current_output_usage {
            return Err(upstream());
        }
        let (response, tokens) =
            events.finish(!call.streaming, model_limits(self.account)?, self.claim.max)?;
        let measured = paid::chat_meter(
            tokens,
            &self.account.model,
            self.observed,
            response["status"] == "completed",
        );
        paid::persist(
            self.gateway,
            self.claim,
            measured,
            self.account,
            self.start,
            self.first_token.filter(|_| call.streaming),
            self.request_id.as_deref(),
        )
        .await?;
        if let Some(frame) = terminal_frame {
            if out.connected() {
                out.send(frame, true).await;
            }
            return Ok(Reply::Streamed(out.status().as_u16()));
        }
        if let Some(mut chunks) = chunks {
            out.send(chunks.encode(&json!({"response":response}), true), true)
                .await;
            return Ok(Reply::Streamed(out.status().as_u16()));
        }
        if call.streaming {
            if out.connected()
                && let Some(stream) = projection.as_mut()
            {
                out.send(stream.finish(&response, tokens), true).await;
            }
            return Ok(Reply::Streamed(out.status().as_u16()));
        }
        headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json; charset=utf-8"),
        );
        Ok(Reply::Accepted(
            (
                StatusCode::OK,
                headers,
                Json(if call.inbound == Inbound::Chat {
                    chat_bridge::completion(&response, call.reply_model(self.claim))
                } else {
                    responses::from_messages(response, call.reply_model(self.claim), tokens, tools)
                }),
            )
                .into_response(),
        ))
    }
}
fn event(frame: &[u8]) -> Result<Option<Value>> {
    let text = std::str::from_utf8(frame).map_err(|_| upstream())?;
    let mut lines = text
        .lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .map(str::trim_start);
    let Some(first) = lines.next() else {
        return Ok(None);
    };
    let mut data = std::borrow::Cow::Borrowed(first);
    for line in lines {
        let s = data.to_mut();
        s.push('\n');
        s.push_str(line);
    }
    if data.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str(&data)
        .map(Some)
        .map_err(|_| upstream())
}
