//! Native OAuth image streams expose the client's model and edit event names.
use super::{Endpoint, evidence::Evidence};
use crate::personal_keys::gateway::images::codex::{dimensions, mime};
use serde_json::{Value, json};
use std::io::Write;

pub(in crate::personal_keys::gateway::images) struct Direct {
    pub endpoint: Endpoint,
    pub model: String,
    pub format: String,
    pub url: bool,
}

impl Direct {
    pub(super) fn event(
        &self,
        mut doc: Value,
        meter: &mut Evidence,
        wire: Option<&mut Vec<u8>>,
    ) -> Result<(), ()> {
        if !doc.is_object()
            || !doc["error"].is_null()
            || matches!(
                doc["type"].as_str(),
                Some("error" | "response.failed" | "response.incomplete")
            )
        {
            return Err(());
        }
        let kind = doc["type"].as_str().unwrap_or("").to_owned();
        if kind.ends_with(".completed")
            && let Some(size) = doc["b64_json"].as_str().and_then(dimensions)
        {
            doc["size"] = size.into();
        }
        meter.observe(&doc, false, true);
        let Some(wire) = wire else { return Ok(()) };
        let kind = if self.endpoint == Endpoint::Edits
            && let Some(suffix) = kind.strip_prefix("image_generation.")
        {
            let renamed = format!("image_edit.{suffix}");
            doc["type"] = renamed.clone().into();
            renamed
        } else {
            kind
        };
        if kind.contains(['\r', '\n', '\0']) {
            return Err(());
        }
        doc["model"] = self.model.as_str().into();
        if self.url
            && let Some(b64) = doc["b64_json"].as_str().filter(|s| !s.is_empty())
        {
            let format = doc["output_format"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&self.format);
            doc["url"] = format!("data:{};base64,{b64}", mime(format)).into();
        }
        if !kind.is_empty() {
            writeln!(wire, "event: {kind}").map_err(|_| ())?;
        }
        wire.extend_from_slice(b"data: ");
        serde_json::to_writer(&mut *wire, &doc).map_err(|_| ())?;
        wire.extend_from_slice(b"\n\n");
        Ok(())
    }

    pub(super) fn completions(mut doc: Value) -> Result<impl Iterator<Item = Value>, ()> {
        if !doc["error"].is_null() {
            return Err(());
        }
        let created = doc["created"]
            .as_i64()
            .filter(|n| *n > 0)
            .unwrap_or_else(|| {
                chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp()
            });
        let data = doc
            .get_mut("data")
            .and_then(Value::as_array_mut)
            .ok_or(())?;
        let mut images = std::mem::take(data)
            .into_iter()
            .filter(|v| v["b64_json"].as_str().is_some_and(|s| !s.trim().is_empty()))
            .peekable();
        if images.peek().is_none() {
            return Err(());
        }
        Ok(std::iter::from_fn(move || {
            let mut item = images.next()?;
            let mut event = json!({"type":"image_generation.completed", "created_at":created});
            event["b64_json"] = item["b64_json"].take();
            for key in ["background", "quality", "size", "output_format"] {
                if let Some(value) = [&item[key], &doc[key]]
                    .into_iter()
                    .filter_map(Value::as_str)
                    .find(|s| !s.is_empty())
                {
                    event[key] = value.into();
                }
            }
            if images.peek().is_none() && doc["usage"].is_object() {
                event["usage"] = doc["usage"].take();
            }
            Some(event)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit() -> Direct {
        Direct {
            endpoint: Endpoint::Edits,
            model: "client-model".into(),
            format: "webp".into(),
            url: true,
        }
    }

    #[test]
    fn direct_edit_previews_and_repeated_results_use_the_original_meter() {
        let direct = edit();
        let mut evidence = Evidence::default();
        let mut wire = Vec::new();
        let preview = json!({"type":"image_generation.partial_image","b64_json":"AA=="});
        direct
            .event(preview, &mut evidence, Some(&mut wire))
            .unwrap();
        assert!(String::from_utf8_lossy(&wire).contains("event: image_edit.partial_image\n"));
        let done = json!({"type":"image_generation.completed","model":"upstream","id":"one","b64_json":"AQ==","usage":{"input_tokens":2,"output_tokens":7}});
        wire.clear();
        direct
            .event(done.clone(), &mut evidence, Some(&mut wire))
            .unwrap();
        let text = String::from_utf8(wire).unwrap();
        let payload: Value = serde_json::from_str(
            text.trim_end()
                .strip_prefix("event: image_edit.completed\ndata: ")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(payload["model"], "client-model");
        assert_eq!(payload["type"], "image_edit.completed");
        assert_eq!(payload["url"], "data:image/webp;base64,AQ==");
        assert_eq!(payload["b64_json"], "AQ==");
        direct.event(done, &mut evidence, None).unwrap();
        assert!(
            direct
                .event(json!({"type":"response.incomplete"}), &mut evidence, None)
                .is_err()
        );
        let (tokens, input, generated) = evidence.usage().unwrap();
        assert_eq!((tokens.output, input, generated), (7, 2, 7));
        assert_eq!(evidence.counter.finish("", 0).count, 1);
    }

    #[test]
    fn plain_json_emits_an_event_for_each_result_and_one_usage_snapshot() {
        let direct = edit();
        let mut evidence = Evidence::default();
        let mut wire = Vec::new();
        let doc = json!({"created":64,"output_format":"png","data":[{"b64_json":"AA=="},{"b64_json":"AQ==","output_format":"jpeg"},{"url":"ignored"}],
            "usage":{"output_tokens":9,"output_tokens_details":{"image_tokens":5}}});
        for event in Direct::completions(doc).unwrap() {
            direct.event(event, &mut evidence, Some(&mut wire)).unwrap();
        }
        let text = String::from_utf8(wire).unwrap();
        assert_eq!(text.matches("event: image_edit.completed").count(), 2);
        assert!(text.contains("data:image/png;base64,AA=="));
        assert!(text.contains("data:image/jpeg;base64,AQ=="));
        assert_eq!(text.matches("\"usage\"").count(), 1);
        assert_eq!(evidence.usage().unwrap().2, 5);
        assert_eq!(evidence.counter.finish("", 0).count, 2);
        for bad in [
            json!([]),
            json!({"data":[]}),
            json!({"error":{"type":"error"}}),
        ] {
            assert!(Direct::completions(bad).is_err());
        }
    }
}
