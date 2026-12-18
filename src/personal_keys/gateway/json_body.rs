use super::{Error, Result};
use axum::body::Bytes;

pub(super) fn empty_base64(url: &str) -> bool {
    url.strip_prefix("data:")
        .and_then(|uri| uri.split_once(';'))
        .and_then(|(_, tail)| tail.strip_prefix("base64,"))
        .is_some_and(|data| data.trim().is_empty())
}

fn control_offsets(bytes: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let mut quoted = false;
    let mut escaped = false;
    bytes.iter().enumerate().filter_map(move |(i, &b)| {
        if quoted && (b < 0x20 || b == 0x7f) {
            escaped = false;
            return Some(i);
        }
        if escaped {
            escaped = false;
        } else if quoted && b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            quoted = !quoted;
        }
        None
    })
}

pub(super) fn normalize(body: Bytes, limit: usize) -> Result<Bytes> {
    let body = if body.starts_with(&[0xef, 0xbb, 0xbf]) {
        body.slice(3..)
    } else {
        body
    };
    let count = control_offsets(&body).count();
    if count == 0 {
        return Ok(body);
    }
    if count > limit.saturating_sub(body.len()) / 5 {
        let unit = if limit >= 1 << 20 {
            format!("{}MB", limit >> 20)
        } else {
            format!("{limit}B")
        };
        return Err(Error::new(
            413,
            "invalid_request_error",
            &format!("Request body too large, limit is {unit}"),
        ));
    }
    let mut output = Vec::with_capacity(body.len() + 5 * count);
    let mut start = 0;
    for i in control_offsets(&body) {
        const HEX: &[u8] = b"0123456789abcdef";
        output.extend_from_slice(&body[start..i]);
        output.extend_from_slice(br"\u00");
        let b = usize::from(body[i]);
        output.extend_from_slice(&[HEX[b >> 4], HEX[b & 15]]);
        start = i + 1;
    }
    output.extend_from_slice(&body[start..]);
    Ok(output.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bom_and_quoted_control_expansion_obey_the_normalized_byte_limit() {
        let raw = Bytes::from_static(b"\xef\xbb\xbf{\n\"x\":\"a\tb\x7fc\\\"\\\\\"}");
        let expected = br#"{
"x":"a\u0009b\u007fc\"\\"}"#;
        assert_eq!(
            normalize(raw.clone(), expected.len()).ok().as_deref(),
            Some(expected.as_slice())
        );
        assert_eq!(normalize(raw, expected.len() - 1).unwrap_err().0, 413);
    }
}
