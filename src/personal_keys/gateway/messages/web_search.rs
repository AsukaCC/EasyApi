use super::{Claim, Error, Gateway, Plan, Result, settlement};
use crate::settings::web_search::{Hit, runtime};
use axum::{
    Json,
    response::{IntoResponse, Response, Sse, sse::Event},
};
use serde_json::{Map, Value, json};
use std::{convert::Infallible, fmt::Write, time::Instant};
use tokio::sync::oneshot;

pub(in crate::personal_keys::gateway) fn only_tool(payload: &Map<String, Value>) -> bool {
    let Some([tool]) = payload
        .get("tools")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
    else {
        return false;
    };
    let kind = tool["type"].as_str().unwrap_or("");
    kind.starts_with("web_search")
        || kind == "google_search"
        || matches!(
            tool["name"].as_str(),
            Some("web_search" | "google_search" | "web_search_20250305")
        )
}

fn query(payload: &Map<String, Value>) -> Option<&str> {
    let last = payload.get("messages")?.as_array()?.last()?;
    if last["role"] != "user" {
        return None;
    }
    let content = &last["content"];
    content
        .as_str()
        .or_else(|| {
            content
                .as_array()?
                .iter()
                .filter(|block| block["type"] == "text")
                .find_map(|block| block["text"].as_str().filter(|s| !s.is_empty()))
        })
        .filter(|s| !s.trim().is_empty())
}

pub(in crate::personal_keys::gateway) async fn forward(
    g: &Gateway,
    plan: &Plan,
    payload: &Map<String, Value>,
    claim: &Claim,
    head: &mut Option<oneshot::Sender<Response>>,
) -> Result<(Response, Option<u16>)> {
    let started = Instant::now();
    let Some(q) = query(payload) else {
        claim.discard_rejected(&g.store).await?;
        return Err(Error::new(502, "upstream_error", "Upstream request failed"));
    };
    let completed = match runtime::search(
        &g.store,
        plan.route.proxy.as_ref(),
        q,
        head.as_mut().ok_or_else(Error::storage)?,
    )
    .await
    {
        Ok(result) => result,
        Err(runtime::Failure::AccountProxy) => return Err(Error::search_proxy_failure()),
        Err(failure) => {
            claim.discard_rejected(&g.store).await?;
            return Err(match failure {
                runtime::Failure::Cancelled => Error::new(499, "api_error", "Client disconnected"),
                runtime::Failure::Unavailable => {
                    Error::new(502, "upstream_error", "Upstream request failed")
                }
                _ => Error::storage(),
            });
        }
    };
    let (base, actual) = claim.receipt_cost(&claim.quote, Default::default(), 0)?;
    let mut tx = g.store.0.begin_with("BEGIN IMMEDIATE").await?;
    completed.confirm(&mut tx).await?;
    let metered=sqlx::query("UPDATE message_calls SET state='metered',web_search_emulated=1,input_tokens=0,output_tokens=0,base_cost=?,actual_cost=?,duration_ms=?,measured_us=? WHERE id=? AND state='sending' AND haiku_cache_version=1")
        .bind(base).bind(actual).bind(started.elapsed().as_millis() as i64)
        .bind(chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros())
        .bind(&claim.id).execute(&mut *tx).await?;
    if metered.rows_affected() != 1 {
        return Err(Error::storage());
    }
    plan.route.record_success(&mut tx).await?;
    tx.commit().await?;
    settlement::settle(&g.store, &claim.id)
        .await
        .map_err(|_| Error::storage())?;
    let model = plan.channel_model.as_deref().unwrap_or_else(|| {
        plan.policy_model(payload["model"].as_str().unwrap_or("claude-sonnet-4-6"))
    });
    let streaming = payload.get("stream").and_then(Value::as_bool) == Some(true);
    Ok((reply(model, q, &completed.hits, streaming), None))
}

fn reply(model: &str, query: &str, hits: &[Hit], streaming: bool) -> Response {
    let id = format!("msg_ws_{}", uuid::Uuid::new_v4());
    let tool = format!("srvtoolu_ws_{}", &uuid::Uuid::new_v4().to_string()[..16]);
    let mut summary = if hits.is_empty() {
        format!("No search results found for: {query}")
    } else {
        format!("Here are the search results for \"{query}\":\n\n")
    };
    let mut blocks = Vec::with_capacity(hits.len());
    for (i, hit) in hits.iter().enumerate() {
        let mut block = json!({"type":"web_search_result","url":hit.url,"title":hit.title});
        if !hit.snippet.is_empty() {
            block["page_content"] = json!(hit.snippet);
        }
        if !hit.page_age.is_empty() {
            block["page_age"] = json!(hit.page_age);
        }
        blocks.push(block);
        writeln!(
            summary,
            "{}. **{}**\n   {}\n   {}\n",
            i + 1,
            hit.title,
            hit.url,
            hit.snippet
        )
        .expect("write to String");
    }
    let use_block =
        json!({"type":"server_tool_use","id":tool,"name":"web_search","input":{"query":query}});
    let result_block = json!({"type":"web_search_tool_result","tool_use_id":tool,"content":blocks});
    let tokens = summary.len() / 4;
    let mut msg = json!({"id":id,"type":"message","role":"assistant","model":model,"content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":0,"output_tokens":0}});
    if !streaming {
        msg["content"] = json!([use_block,result_block,{"type":"text","text":summary}]);
        msg["stop_reason"] = "end_turn".into();
        msg["usage"]["output_tokens"] = tokens.into();
        return Json(msg).into_response();
    }
    let mut frames = vec![json!({"type":"message_start","message":msg})];
    for (index, block) in [use_block, result_block].into_iter().enumerate() {
        frames.push(json!({"type":"content_block_start","index":index,"content_block":block}));
        frames.push(json!({"type":"content_block_stop","index":index}));
    }
    frames.extend([
        json!({"type":"content_block_start","index":2,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":summary}}),
        json!({"type":"content_block_stop","index":2}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":tokens}}),
        json!({"type":"message_stop"}),
    ]);
    let events = futures_util::stream::iter(frames.into_iter().map(|frame| {
        Ok::<_, Infallible>(
            Event::default()
                .event(frame["type"].as_str().expect("typed search event"))
                .data(frame.to_string()),
        )
    }));
    (
        [
            ("cache-control", "no-cache"),
            ("connection", "keep-alive"),
            ("x-accel-buffering", "no"),
        ],
        Sse::new(events),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_tool_and_the_final_user_message_control_interception() {
        let mut payload = json!({"tools":[{"name":"google_search"}],"messages":[
            {"role":"user","content":"earlier"},
            {"role":"user","content":[{"type":"text","text":""},{"type":"image"},{"type":"text","text":"天气"},{"type":"text","text":"later"}]}
        ]});
        assert!(only_tool(payload.as_object().unwrap()));
        assert_eq!(query(payload.as_object().unwrap()), Some("天气"));
        payload["tools"] = json!([{"type":"web_search_20250305"},{"name":"local"}]);
        assert!(!only_tool(payload.as_object().unwrap()));
        payload["messages"][1]["role"] = "assistant".into();
        assert_eq!(query(payload.as_object().unwrap()), None);
    }

    #[tokio::test]
    async fn both_wire_formats_share_content_ids_and_utf8_byte_estimate() {
        let hits = [Hit {
            url: "https://example.test/".into(),
            title: "结果".into(),
            snippet: "摘要".into(),
            page_age: String::new(),
        }];
        let read = async |stream| {
            let response = reply("sample", "天气", &hits, stream);
            axum::body::to_bytes(response.into_body(), 16_384)
                .await
                .unwrap()
        };
        let msg: Value = serde_json::from_slice(&read(false).await).unwrap();
        let blocks = msg["content"].as_array().unwrap();
        assert_eq!(blocks[0]["id"], blocks[1]["tool_use_id"]);
        assert_eq!(blocks[1]["content"][0]["page_content"], "摘要");
        assert!(blocks[1]["content"][0].get("page_age").is_none());
        assert_eq!(
            msg["usage"]["output_tokens"],
            blocks[2]["text"].as_str().unwrap().len() / 4
        );
        let data = String::from_utf8(read(true).await.to_vec()).unwrap();
        let events: Vec<Value> = data
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(events.len(), 10);
        assert_eq!(
            events[1]["content_block"]["id"],
            events[3]["content_block"]["tool_use_id"]
        );
        assert_eq!(events[6]["delta"]["text"], blocks[2]["text"]);
        assert_eq!(
            events[8]["usage"]["output_tokens"],
            msg["usage"]["output_tokens"]
        );
        assert_eq!(events[9]["type"], "message_stop");
    }
}
