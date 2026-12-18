//! Async JSON submissions check the Go envelope's stream flag before protocol validation.
use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use std::fmt;

struct StreamFlag;

impl<'de> Visitor<'de> for StreamFlag {
    type Value = bool;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an image request object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<bool, A::Error> {
        let mut stream = false;
        while let Some(key) = fields.next_key::<String>()? {
            // Go's Unicode case folding also matches the long s to ASCII S.
            if key.eq_ignore_ascii_case("stream")
                || key
                    .strip_prefix('ſ')
                    .is_some_and(|tail| tail.eq_ignore_ascii_case("tream"))
            {
                if let Some(value) = fields.next_value::<Option<bool>>()? {
                    stream = value;
                }
            } else {
                fields.next_value::<IgnoredAny>()?;
            }
        }
        Ok(stream)
    }
}

pub(super) fn requested(content_type: &str, body: &[u8]) -> bool {
    if content_type
        .trim_start()
        .get(.."multipart/form-data".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("multipart/form-data"))
    {
        return false;
    }
    let mut json = serde_json::Deserializer::from_slice(body);
    matches!(json.deserialize_map(StreamFlag), Ok(true)) && json.end().is_ok()
}

#[cfg(test)]
mod tests {
    use super::requested;

    #[test]
    fn reads_only_boolean_stream_fields_in_wire_order() {
        for (body, expected) in [
            (r#"{"n":0,"Stream":true}"#, true),
            (r#"{"ſtream":true,"STREAM":null}"#, true),
            (r#"{"stream":true,"Stream":false}"#, false),
            (r#"{"Stream":"yes","stream":true}"#, false),
            (r#"{"data":{"stream":true}}"#, false),
            (r#"{"stream":true} []"#, false),
        ] {
            assert_eq!(requested("application/json", body.as_bytes()), expected);
        }
        assert!(!requested(
            " Multipart/Form-Data; boundary=x",
            br#"{"stream":true}"#
        ));
    }
}
