use super::*;
use percent_encoding::percent_decode_str;
use reqwest::Url;

pub(super) fn failure() -> Error {
    Error::new(502, "upstream_error", "Upstream video request failed")
}

fn video_url(doc: &Value) -> Option<&str> {
    doc["video"]["url"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
pub(super) fn billable(doc: &Value) -> bool {
    doc["status"]
        .as_str()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("done"))
        && video_url(doc).is_some()
}
fn relay(raw: &str, task: &str) -> bool {
    // Inspect only the path. The authority in a response never determines
    // where the relay credential will be sent.
    let Ok(uri) = raw.trim().parse::<axum::http::Uri>() else {
        return false;
    };
    let mut segments = uri.path().trim_matches('/').rsplit('/');
    segments.next() == Some("content")
        && segments
            .next()
            .is_some_and(|s| percent_decode_str(s).eq(task.bytes()))
        && segments.next() == Some("videos")
}
pub(super) fn signed_url(doc: &Value, task: &str) -> Result<Option<Url>> {
    let Some(raw) = video_url(doc) else {
        return Ok(None);
    };
    if relay(raw, task) {
        return Ok(None);
    }
    let authority = raw
        .split_once("://")
        .map(|(_, tail)| tail.split(['/', '?', '#']).next().unwrap_or(""));
    if authority.is_none_or(|host| host.is_empty() || host.contains('@'))
        || raw.contains('\\')
        || raw.chars().any(char::is_control)
    {
        return Err(failure());
    }
    let url = Url::parse(raw).map_err(|_| failure())?;
    if url.scheme() != "https"
        || url.host_str() != Some("vidgen.x.ai")
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(failure());
    }
    Ok(Some(url))
}
pub(super) fn rewrite(doc: &mut Value, task: &str, path: &str) -> bool {
    let known = video_url(doc).is_some();
    if known {
        doc["video"]["url"] = path.into();
    }
    fn walk(v: &mut Value, id: &str, path: &str) -> bool {
        let mut changed = false;
        match v {
            Value::String(s) if s != path && relay(s, id) => {
                *s = path.into();
                changed = true;
            }
            Value::Object(obj) => {
                for item in obj.values_mut() {
                    changed |= walk(item, id, path);
                }
            }
            Value::Array(arr) => {
                for item in arr {
                    changed |= walk(item, id, path);
                }
            }
            _ => (),
        }
        changed
    }
    walk(doc, task, path) || known
}
