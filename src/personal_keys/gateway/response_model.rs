//! Provider declarations are observed on the original JSON, before client model rewriting.
use regex_syntax::hir::{ClassUnicode, ClassUnicodeRange};
use serde_json::Value;

#[derive(Default)]
pub(super) struct Observation {
    pub images: Option<Box<crate::image_request::output::ImageCounter>>,
    pub searches: super::grok_search::Calls,
    pub tier: Option<super::ServiceTier>,
    model: Option<String>,
    pub conflict: bool,
    redacted: bool,
    non_text_charge: bool,
}

impl Observation {
    pub fn for_responses(claim: &super::messages::Claim) -> Self {
        Self {
            images: claim.responses_image.is_some().then(Box::default),
            ..Self::default()
        }
    }

    pub fn has_images(&self) -> bool {
        self.images
            .as_ref()
            .is_some_and(|images| images.has_output())
    }

    pub fn openai(&mut self, event: &Value, secret: impl Fn(&str) -> bool) {
        self.openai_frame(event, true, secret);
    }

    pub fn openai_frame(&mut self, event: &Value, has_turn: bool, secret: impl Fn(&str) -> bool) {
        let body = event.get("response").unwrap_or(event);
        let kind = event["type"].as_str().unwrap_or("").trim();
        if let Some(images) = &mut self.images {
            if kind.is_empty() {
                images.json(event);
            } else {
                images.event(event);
            }
        }
        // Final items may be sent as individual events and omitted from response.output.
        self.non_text_charge |= event["data"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| image_payload(item, &["url", "b64_json"]))
        }) || kind == "response.output_item.done"
            && billable_output(&event["item"])
            || kind == "image_generation.completed"
                && billable_output(
                    event
                        .get("item")
                        .or_else(|| event.get("output"))
                        .unwrap_or(event),
                )
            || body["output"]
                .as_array()
                .is_some_and(|items| items.iter().any(billable_output))
            || matches!(kind, "response.output_audio.delta" | "response.audio.delta")
                && event["delta"].as_str().is_some_and(|s| !s.is_empty());
        let terminal = matches!(
            event["type"].as_str().map(str::trim),
            Some(
                "response.completed"
                    | "response.done"
                    | "response.failed"
                    | "response.incomplete"
                    | "response.cancelled"
                    | "response.canceled"
            )
        );
        if has_turn {
            if (terminal || kind.is_empty())
                && let Some(tier) = [&body["service_tier"], &event["service_tier"]]
                    .into_iter()
                    .filter_map(Value::as_str)
                    .find_map(|v| {
                        if v.trim().eq_ignore_ascii_case("standard") {
                            Some(super::ServiceTier::Default)
                        } else {
                            super::ServiceTier::normalize(v)
                        }
                    })
            {
                self.tier = Some(tier);
            }
            self.observe(event, "response", terminal, secret);
        }
    }

    pub fn anthropic(&mut self, event: &Value, secret: impl Fn(&str) -> bool) {
        self.non_text_charge |= [&event["usage"], &event["message"]["usage"]]
            .into_iter()
            .any(|u| {
                ["web_search_requests", "web_fetch_requests"]
                    .iter()
                    .any(|key| u["server_tool_use"][key].as_u64().is_some_and(|n| n > 0))
            });
        self.observe(event, "message", false, secret);
    }

    fn observe(
        &mut self,
        event: &Value,
        envelope: &str,
        terminal: bool,
        secret: impl Fn(&str) -> bool,
    ) {
        let Some(raw) = [&event[envelope]["model"], &event["model"]]
            .into_iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .find(|m| !m.is_empty())
        else {
            return;
        };
        self.declare(raw, terminal, secret);
    }

    pub fn gemini(&mut self, event: &Value, secret: impl Fn(&str) -> bool) {
        if let Some(model) = [
            "/modelVersion",
            "/response/modelVersion",
            "/response/response/modelVersion",
        ]
        .into_iter()
        .find_map(|path| {
            event
                .pointer(path)?
                .as_str()
                .map(str::trim)
                .filter(|v| !v.is_empty())
        }) {
            self.declare(model, true, secret);
        }
    }

    fn declare(&mut self, raw: &str, terminal: bool, secret: impl Fn(&str) -> bool) {
        // Check the whole field before truncation, including credentials spanning the boundary.
        if self.redacted || secret(raw) {
            self.redacted = true;
            self.model = None;
            return;
        }
        let end = raw.char_indices().nth(200).map_or(raw.len(), |(n, _)| n);
        let name = &raw[..end];
        if let Some(previous) = &self.model {
            self.conflict |= !equal_fold(previous, name);
            if !terminal || previous == name {
                return;
            }
        }
        self.model = Some(name.to_owned());
    }

    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub fn distinct_declaration(&self, baseline: &str) -> Option<&str> {
        self.model().filter(|m| {
            !self.conflict
                && self.searches.count() == 0
                && !self.has_images()
                && !self.non_text_charge
                && !equal_fold(m, baseline.trim())
        })
    }

    pub fn mismatch(&self, sent: &str) -> Option<bool> {
        let response = self.model()?;
        let sent = sent.trim();
        Some(
            !equal_fold(sent, response)
                && grok_build(sent).is_none_or(|family| Some(family) != grok_build(response)),
        )
    }
}

fn image_payload(item: &Value, fields: &[&str]) -> bool {
    fields
        .iter()
        .any(|key| item[key].as_str().is_some_and(|s| !s.trim().is_empty()))
}

fn billable_output(item: &Value) -> bool {
    let kind = item["type"].as_str().unwrap_or("").trim();
    if matches!(
        kind,
        "" | "image_generation_call" | "image_generation.completed"
    ) {
        return item.get("partial_image_b64").is_none()
            && image_payload(item, &["result", "b64_json", "url"]);
    }
    matches!(
        kind,
        "video_generation_call"
            | "web_search_call"
            | "x_search_call"
            | "tool_search_call"
            | "output_audio"
            | "audio"
    ) || item["content"].as_array().is_some_and(|parts| {
        parts
            .iter()
            .any(|part| matches!(part["type"].as_str(), Some("audio" | "output_audio")))
    })
}

fn grok_build(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "grok-4.5" | "grok-4.5-latest" | "grok-4.5-build" => Some("4.5"),
        "grok-4.6" | "grok-4.6-latest" | "grok-4.6-build" => Some("4.6"),
        "grok-4.7" | "grok-4.7-latest" | "grok-4.7-build" => Some("4.7"),
        _ => None,
    }
}

// Go's EqualFold uses single-code-point Unicode folding, including final sigma
// and Kelvin sign. Multi-code-point expansions do not match.
fn equal_fold(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    let mut right = b.chars();
    for c in a.chars() {
        let Some(d) = right.next() else { return false };
        if c.eq_ignore_ascii_case(&d) {
            continue;
        }
        if c.is_ascii() && d.is_ascii() {
            return false;
        }
        let mut class = ClassUnicode::new([ClassUnicodeRange::new(c, c)]);
        class.case_fold_simple();
        if !class
            .ranges()
            .iter()
            .any(|range| (range.start()..=range.end()).contains(&d))
        {
            return false;
        }
    }
    right.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn charged_media_and_search_exclude_the_model_only_from_repricing() {
        let mut o = Observation::default();
        o.openai(&json!({"type":"response.output_item.done","item":{"type":"image_generation_call","result":"fixture"}}), |_| false);
        o.openai(
            &json!({"type":"response.done","response":{"model":"cheaper","output":[]}}),
            |_| false,
        );
        assert_eq!(o.model(), Some("cheaper"));
        assert_eq!(o.distinct_declaration("baseline"), None);
        let mut a = Observation::default();
        a.anthropic(
            &json!({"model":"cheaper","usage":{"server_tool_use":{"web_search_requests":1}}}),
            |_| false,
        );
        assert_eq!(a.distinct_declaration("baseline"), None);
    }

    #[test]
    fn observes_original_declarations_and_keeps_conflicts_across_terminal_events() {
        let mut o = Observation::default();
        let public = |_: &str| false;
        o.openai(&json!({"response":{"model":" "},"model":"  ΩΣ "}), public);
        o.openai(
            &json!({"response":{"model":"ως"},"model":"ignored"}),
            public,
        );
        assert_eq!(o.model(), Some("ΩΣ"));
        assert!(!o.conflict);
        o.openai(
            &json!({"type":"response.done","response":{"model":"GROK-4.6-BUILD"}}),
            public,
        );
        assert!(o.conflict);
        assert_eq!(o.model(), Some("GROK-4.6-BUILD"));
        assert_eq!(o.mismatch("grok-4.6-latest"), Some(false));
        assert_eq!(o.mismatch("grok-4.7"), Some(true));
        let mut a = Observation::default();
        let wide = "价".repeat(201);
        a.anthropic(&json!({"message":{"model":wide}}), public);
        assert_eq!(a.model().unwrap().chars().count(), 200);
        a.anthropic(&json!({"model":"other"}), public);
        assert!(a.conflict);
        assert_eq!(a.model().unwrap().chars().count(), 200);
        a.anthropic(&json!({"model":format!("{wide}private-marker")}), |s| {
            s.contains("private-marker")
        });
        assert_eq!(a.model(), None);
        a.anthropic(&json!({"model":"restored"}), public);
        assert_eq!(a.mismatch("restored"), None);
    }
}
