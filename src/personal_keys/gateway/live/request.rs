//! Decode the two Live offer formats. Form file parts do not count as form values.
use super::{Error, Result};
use axum::body::Bytes;
use serde::de::{Deserializer as _, MapAccess, Visitor};
use serde_json::{Map, Value, value::RawValue};
use std::{collections::BTreeMap, fmt};

fn invalid(message: &str) -> Error {
    Error::new(400, "invalid_request_error", message)
}

#[derive(Default, serde::Serialize)]
pub(super) struct Offer {
    sdp: String,
    session: Option<Box<RawValue>>,
}

struct Fields;

impl<'de> Visitor<'de> for Fields {
    type Value = Offer;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a Live offer object")
    }

    fn visit_unit<E>(self) -> std::result::Result<Offer, E> {
        Ok(Offer::default())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Offer, A::Error> {
        let mut offer = Offer::default();
        while let Some(key) = map.next_key::<String>()? {
            if key.eq_ignore_ascii_case("sdp") {
                if let Some(sdp) = map.next_value::<Option<String>>()? {
                    offer.sdp = sdp;
                }
            } else if key.eq_ignore_ascii_case("session") {
                offer.session = Some(map.next_value()?);
            } else {
                map.next_value::<serde::de::IgnoredAny>()?;
            }
        }
        Ok(offer)
    }
}

pub(super) struct Session {
    pub model: String,
    pub body: Map<String, Value>,
}

impl Session {
    // For a successfully created call only. Do not recalculate imported receipts
    // or run a second account mapping over the sent session model.
    pub(super) fn billing_rate(
        &self,
        plan: &crate::groups::RatePlan,
    ) -> (i64, Option<crate::groups::FrozenDiscount>) {
        let model = match self.model.trim() {
            "" => "gpt-live",
            name => name,
        };
        (plan.base_e8, plan.eligible.select(model).cloned())
    }
}

impl Offer {
    pub(super) fn prepare(&mut self, rules: &BTreeMap<String, String>) -> Result<Session> {
        if self.sdp.trim().is_empty() {
            return Err(invalid("sdp is required"));
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| invalid("session must be valid JSON"))?;
        let raw = session.get();
        if !raw.trim_start().starts_with('{') {
            return Err(invalid("session must be a JSON object"));
        }
        // The pinned handler resolves models on the raw session, before the
        // moderation payload is decoded. A map alone loses duplicate field order.
        let original = gjson::get(raw, "model");
        let forwarded = (original.kind() == gjson::Kind::String)
            .then(|| crate::groups::forwarded_model(rules, original.str()))
            .flatten();
        let model = forwarded.unwrap_or_else(|| original.str()).trim();
        let retired = crate::accounts::dispatch::retired;
        if retired(model)
            || ["session.model", "response.model"].iter().any(|path| {
                let value = gjson::get(raw, path);
                value.kind() == gjson::Kind::String && retired(value.str())
            })
        {
            return Err(invalid(
                "GPT-5.4 and GPT-5.5 model families have been retired",
            ));
        }
        let model = model.to_owned();
        if let Some(mapped) = forwarded {
            // A direct GJSON field lookup borrows its quoted token from the input.
            // Replace that token only, even if another field has the same value.
            let token = original.json();
            let start = (token.as_ptr() as usize)
                .checked_sub(raw.as_ptr() as usize)
                .ok_or_else(Error::storage)?;
            let end = start.checked_add(token.len()).ok_or_else(Error::storage)?;
            if raw.get(start..end) != Some(token) {
                return Err(Error::storage());
            }
            let mut rewritten = raw.to_owned();
            rewritten.replace_range(start..end, &serde_json::to_string(mapped)?);
            *session = RawValue::from_string(rewritten)?;
        }
        let body = serde_json::from_str(session.get())
            .map_err(|_| invalid("session must be valid JSON"))?;
        Ok(Session { model, body })
    }
}

pub(super) async fn offer(content_type: &str, bytes: Bytes) -> Result<Offer> {
    if !content_type
        .to_ascii_lowercase()
        .starts_with("multipart/form-data")
    {
        let mut de = serde_json::Deserializer::from_slice(&bytes);
        let offer = de
            .deserialize_any(Fields)
            .map_err(|_| invalid("request body must be valid JSON"))?;
        de.end()
            .map_err(|_| invalid("request body must contain one JSON object"))?;
        return Ok(offer);
    }
    let boundary = multer::parse_boundary(content_type).map_err(|_| invalid("sdp is required"))?;
    let stream = futures_util::stream::once(async { Ok::<_, std::io::Error>(bytes) });
    let mut form = multer::Multipart::new(stream, boundary);
    let (mut sdp, mut session) = (None, None);
    while let Some(field) = form
        .next_field()
        .await
        .map_err(|_| invalid("sdp is required"))?
    {
        // Go's multipart.Reader.ReadForm treats filename="" as a regular value.
        if field.file_name().is_some_and(|name| !name.is_empty()) {
            continue;
        }
        let dest = match field.name() {
            Some("sdp") if sdp.is_none() => &mut sdp,
            Some("session") if session.is_none() => &mut session,
            _ => continue,
        };
        *dest = Some(
            form_value(field)
                .await
                .map_err(|_| invalid("sdp is required"))?,
        );
    }
    let sdp = String::from_utf8_lossy(sdp.as_deref().unwrap_or_default()).into_owned();
    if sdp.trim().is_empty() {
        return Err(invalid("sdp is required"));
    }
    let session = serde_json::from_slice(session.as_deref().unwrap_or_default())
        .map_err(|_| invalid("session must be valid JSON"))?;
    Ok(Offer {
        sdp,
        session: Some(session),
    })
}

async fn form_value(field: multer::Field<'_>) -> std::result::Result<Bytes, ()> {
    let quoted = field
        .headers()
        .get("content-transfer-encoding")
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"quoted-printable"));
    let data = field.bytes().await.map_err(|_| ())?;
    if quoted {
        Ok(
            quoted_printable::decode(data, quoted_printable::ParseMode::Robust)
                .map_err(|_| ())?
                .into(),
        )
    } else {
        Ok(data)
    }
}

// The shared routing middleware reads a top-level model before the Live handler
// checks its group and parses the SDP/session. A form file is not a model.
pub(super) async fn routing_model(
    content_type: &str,
    bytes: &Bytes,
    rules: &std::collections::BTreeMap<String, String>,
) -> Result<String> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        let model = gjson::get(text, "model");
        if model.kind() == gjson::Kind::String {
            return Ok(model.str().trim().to_owned());
        }
    }
    let Ok(boundary) = multer::parse_boundary(content_type.trim()) else {
        return Ok(String::new());
    };
    let stream = futures_util::stream::once(async { Ok::<_, std::io::Error>(bytes.clone()) });
    let mut form = multer::Multipart::new(stream, boundary.trim());
    while let Ok(Some(field)) = form.next_field().await {
        if field.name() != Some("model") || field.file_name().is_some_and(|name| !name.is_empty()) {
            continue;
        }
        let Ok(data) = form_value(field).await else {
            break;
        };
        let model = String::from_utf8_lossy(&data).trim().to_owned();
        if crate::groups::forwarded_model(rules, &model).is_some() {
            // The Go rewrite copies all subsequent parts. A truncated form
            // fails routing even when its model was the first complete part.
            while form
                .next_field()
                .await
                .map_err(|_| invalid("Invalid model forwarding request body"))?
                .is_some()
            {}
        }
        return Ok(model);
    }
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn live_billing_rate_uses_sent_session_model_or_default() {
        use crate::groups::{RateModel, RateProfile, rate_plan_for_profile};
        use sqlx::Connection;
        let mut db = sqlx::SqliteConnection::connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query("CREATE TABLE groups(id TEXT, rate_units INTEGER, config TEXT)")
            .execute(&mut db)
            .await
            .unwrap();
        let rules = ["alias", "sent", "gpt-live"].map(|name| {
            serde_json::json!({
                "id":name,"model":name,"enabled":true,"discount_coefficient":0.5,
                "start_at":"2026-01-01T00:00:00Z","end_at":"2027-01-01T00:00:00Z"
            })
        });
        sqlx::query("INSERT INTO groups VALUES('g',10000,?)")
            .bind(serde_json::json!({"dynamic_rate_rules":rules}).to_string())
            .execute(&mut db)
            .await
            .unwrap();
        let profile = RateProfile::test_default();
        let plan = rate_plan_for_profile(
            &mut db,
            "u",
            "g",
            "2026-12-15T00:00:00Z".parse().unwrap(),
            false,
            &profile,
            RateModel::Pending("alias"),
        )
        .await
        .unwrap();
        for (raw, expected) in [("alias", "sent"), (" ", "gpt-live")] {
            let json = serde_json::json!({"sdp":"fixture", "session":{"model":raw}}).to_string();
            let mut input = offer("application/json", json.into()).await.ok().unwrap();
            let session = input
                .prepare(&[("alias".into(), "sent".into())].into())
                .ok()
                .unwrap();
            let (rate, discount) = session.billing_rate(&plan);
            assert_eq!(rate, 100_000_000);
            assert_eq!(discount.unwrap().rule_id, expected);
        }
        assert_eq!(plan.discount.unwrap().rule_id, "alias");
    }

    #[tokio::test]
    async fn both_formats_retain_sdp_and_patch_only_the_selected_model() {
        let sdp = "v=0\r\ns=fixture\r\n";
        let raw =
            r#"{ "note":"alias", "mo\u0064el":"al\u0069as", "model":"second", "opaque":1.000 }"#;
        let content = format!(
            "--offer\r\nContent-Disposition: form-data; name=\"sdp\"\r\n\r\n{sdp}\r\n--offer\r\nContent-Disposition: form-data; name=\"session\"\r\n\r\n{raw}\r\n--offer--\r\n"
        );
        let json = format!(
            r#"{{"sdp":{},"session":{raw}}}"#,
            serde_json::to_string(sdp).unwrap()
        );
        for (kind, bytes) in [
            ("application/json", json),
            ("multipart/form-data; boundary=offer", content),
        ] {
            let mut offer = offer(kind, bytes.into()).await.ok().expect("valid offer");
            let unchanged = offer.prepare(&BTreeMap::new()).ok().expect("valid session");
            assert_eq!(unchanged.model, "alias");
            assert_eq!(offer.sdp, sdp);
            assert_eq!(offer.session.as_ref().unwrap().get(), raw);
            let rules = BTreeMap::from([("alias".into(), "new\"model".into())]);
            let mapped = offer.prepare(&rules).ok().expect("mapped session");
            assert_eq!(mapped.model, "new\"model");
            assert_eq!(mapped.body["model"], "second");
            let wire = serde_json::to_string(&offer).unwrap();
            let expected = raw.replace(r#""al\u0069as""#, r#""new\"model""#);
            assert_eq!(
                wire,
                format!(
                    r#"{{"sdp":{},"session":{expected}}}"#,
                    serde_json::to_string(sdp).unwrap()
                )
            );
        }
    }
}
