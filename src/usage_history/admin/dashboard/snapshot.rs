use super::{Options, Query, View, users};
use crate::usage_history::{
    Error, Result,
    admin::query_cache::{Key, QueryCache, filter_key},
    ok,
};
use axum::{
    body::Bytes,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Instant;

pub(super) fn key(q: &Query, opt: &Options<'_>, users_limit: usize) -> Key {
    let chart = match opt.view {
        View::Trend => "trend",
        View::Models => "models",
        View::Groups => "groups",
        View::Snapshot => "snapshot",
    };
    let selectors = match opt.view {
        View::Snapshot => json!([
            opt.stats,
            opt.trend,
            opt.models,
            opt.groups,
            opt.hourly,
            opt.trend_model,
            opt.users_limit.is_some(),
            users_limit
        ]),
        View::Trend => json!([opt.hourly, opt.trend_model]),
        View::Models => json!(opt.source),
        View::Groups => Value::Null,
    };
    let fields = json!([chart, filter_key(q), q.f.zone.name(), selectors]);
    Sha256::digest(fields.to_string().as_bytes()).into()
}

// Acquire component locks in the same order for every snapshot before opening SQLite.
pub(super) struct Component {
    view: View,
    field: &'static str,
    pub key: Key,
    cached: Option<Bytes>,
}
impl Component {
    pub fn for_snapshot(q: &Query, opt: &Options<'_>) -> Vec<Self> {
        if opt.view != View::Snapshot {
            return Vec::new();
        }
        [
            (View::Trend, "trend", opt.trend),
            (View::Models, "models", opt.models),
            (View::Groups, "groups", opt.groups),
        ]
        .into_iter()
        .filter(|(_, _, enabled)| *enabled)
        .map(|(view, field, _)| Self {
            view,
            field,
            key: key(q, &Options { view, ..*opt }, 0),
            cached: None,
        })
        .collect()
    }

    pub fn reuse(&mut self, cache: &QueryCache, opt: &mut Options<'_>) {
        self.cached = cache.results.get(self.key, Instant::now());
        if self.cached.is_some() {
            match self.view {
                View::Trend => opt.trend = false,
                View::Models => opt.models = false,
                View::Groups => opt.groups = false,
                View::Snapshot => unreachable!(),
            }
        }
    }

    pub fn finish(self, cache: &QueryCache, data: &mut Value) -> Result<()> {
        if let Some(bytes) = self.cached {
            let mut component: Payload =
                serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?;
            let rows = component.data[self.field].take();
            if !rows.as_array().ok_or(Error::Storage)?.is_empty() {
                data[self.field] = rows;
            }
        } else {
            // Standalone charts always have an array, whereas a snapshot omits empty charts.
            let mut component =
                json!({"start_date": data["start_date"], "end_date": data["end_date"]});
            if self.view == View::Trend {
                component["granularity"] = data["granularity"].clone();
            }
            let rows = data.get_mut(self.field);
            let present = rows.is_some();
            component[self.field] = rows.map(Value::take).unwrap_or_else(|| json!([]));
            let mut payload = Payload {
                data: component,
                users: None,
            };
            payload.save(Some((cache, self.key)))?;
            if present {
                data[self.field] = payload.data[self.field].take();
            }
        }
        Ok(())
    }
}

// Store sparse buckets. Zero-filling an hourly range remains a streaming HTTP operation.
#[derive(Serialize, Deserialize)]
pub(super) struct Payload {
    pub data: Value,
    pub users: Option<users::Series>,
}

impl Payload {
    pub fn save(&self, target: Option<(&QueryCache, Key)>) -> Result<Bytes> {
        let bytes = Bytes::from(serde_json::to_vec(self).map_err(|_| Error::Storage)?);
        if let Some((cache, key)) = target {
            cache.results.insert(key, bytes.clone(), Instant::now());
        }
        Ok(bytes)
    }
}

pub(super) fn response(
    bytes: &[u8],
    loaded: Option<Payload>,
    conditional: Option<&HeaderMap>,
) -> Result<Response> {
    let tag = conditional.map(|_| format!("\"{:x}\"", Sha256::digest(bytes)));
    let matched = conditional
        .zip(tag.as_deref())
        .is_some_and(|(headers, tag)| {
            headers
                .get_all(header::IF_NONE_MATCH)
                .iter()
                .filter_map(|v| v.to_str().ok())
                .flat_map(|value| value.split(','))
                .map(str::trim)
                .any(|item| item == "*" || item.strip_prefix("W/").unwrap_or(item) == tag)
        });
    let mut response = if matched {
        (
            StatusCode::NOT_MODIFIED,
            [(header::CACHE_CONTROL, "private, no-store")],
        )
            .into_response()
    } else {
        let status = if loaded.is_some() { "miss" } else { "hit" };
        let payload = match loaded {
            Some(value) => value,
            None => serde_json::from_slice(bytes).map_err(|_| Error::Storage)?,
        };
        let mut res = match payload.users {
            Some(series) => series.response("users_trend", payload.data),
            None => ok(payload.data),
        };
        res.headers_mut()
            .insert("x-snapshot-cache", HeaderValue::from_static(status));
        res
    };
    if let Some(tag) = tag {
        response
            .headers_mut()
            .insert(header::ETAG, tag.parse().map_err(|_| Error::Storage)?);
        response
            .headers_mut()
            .append(header::VARY, HeaderValue::from_static("If-None-Match"));
    }
    Ok(response)
}
