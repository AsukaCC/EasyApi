use serde::Serialize;
use serde_json::Value;

// Go unmarshals numbers in map[string]any as float64 before hashing the JSON.
pub(crate) fn normalize_numbers(value: &mut Value) -> Option<()> {
    match value {
        Value::Number(n) => {
            let x = n.as_f64()?;
            if !x.is_finite() {
                return None;
            }
            let mut buffer = ryu_js::Buffer::new();
            let s = if x == 0.0 && x.is_sign_negative() {
                "-0"
            } else {
                buffer.format_finite(x)
            };
            *n = serde_json::Number::from_string_unchecked(s.to_owned());
        }
        Value::Array(a) => a.iter_mut().try_for_each(normalize_numbers)?,
        Value::Object(o) => {
            o.sort_keys();
            o.values_mut().try_for_each(normalize_numbers)?;
        }
        _ => {}
    }
    Some(())
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Option<String> {
    Some(
        serde_json::to_string(value)
            .ok()?
            .replace('&', "\\u0026")
            .replace('<', "\\u003c")
            .replace('>', "\\u003e")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029"),
    )
}
