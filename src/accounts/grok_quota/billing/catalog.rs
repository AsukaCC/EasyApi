//! Best-effort model catalog observation after a successful explicit quota query.
use super::*;
use crate::accounts::dispatch;
use std::collections::BTreeSet;

pub(in crate::accounts) const KEY: &str = "grok_observed_models";
fn time(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str()?.parse().ok()
}

#[derive(Deserialize)]
struct Entry {
    id: Option<String>,
    model: Option<String>,
    #[serde(rename = "modelId")]
    camel_id: Option<String>,
    model_id: Option<String>,
    slug: Option<String>,
    name: Option<String>,
    #[serde(rename = "_meta")]
    meta: Option<Value>,
}
impl Entry {
    fn candidates(&self) -> impl Iterator<Item = &str> {
        [
            &self.model,
            &self.camel_id,
            &self.model_id,
            &self.id,
            &self.slug,
        ]
        .into_iter()
        .filter_map(|s| s.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    }
    fn id(&self) -> String {
        let meta = self.meta.as_ref().and_then(|m| Entry::deserialize(m).ok());
        let candidate = self
            .candidates()
            .next()
            .or_else(|| meta.as_ref()?.candidates().next())
            .or_else(|| {
                meta.as_ref()?
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .or(self.name.as_deref())
            .unwrap_or("")
            .trim();
        candidate
            .strip_prefix("models/")
            .unwrap_or(candidate)
            .trim()
            .to_owned()
    }
}
pub(in crate::accounts) fn model_ids(
    value: &Value,
    secret: impl Fn(&str) -> bool,
) -> std::result::Result<BTreeSet<String>, &'static str> {
    let mut lists = Vec::new();
    if let Some(list) = value.as_array() {
        lists.push(list);
    } else if value.is_object() && value["error"].is_null() {
        for key in ["data", "models"] {
            if let Some(list) = value.get(key) {
                lists.push(list.as_array().ok_or("invalid_response")?);
            }
        }
    }
    if lists.is_empty() {
        return Err("invalid_response");
    }
    let mut ids = BTreeSet::new();
    for item in lists.into_iter().flatten() {
        let id = match item {
            Value::String(s) => s.trim().to_owned(),
            Value::Object(_) => Entry::deserialize(item)
                .map_err(|_| "invalid_response")?
                .id(),
            _ => return Err("invalid_response"),
        };
        if !id.is_empty() && !dispatch::retired(&id) {
            if secret(&id) {
                return Err("invalid_response");
            }
            ids.insert(id);
        }
    }
    if ids.is_empty() {
        return Err("empty_catalog");
    }
    Ok(ids)
}

pub(in crate::accounts) enum Observation<'a> {
    Success(&'a BTreeSet<String>),
    Fallback,
    Failure(&'static str),
}

impl Observation<'_> {
    pub(in crate::accounts) fn merge(
        &self,
        fields: &mut PrivateFields,
        started: DateTime<Utc>,
        finished: DateTime<Utc>,
        scope: Option<&Value>,
    ) -> bool {
        let snapshot = fields
            .extra
            .get_or_insert_with(Default::default)
            .entry(KEY)
            .or_insert(Value::Null);
        if !snapshot.is_object() {
            *snapshot = json!({"models":null,"fetched_at":""});
        }
        let latest = time(&snapshot["last_attempt"]["started_at"]).is_none_or(|t| t < started);
        if latest {
            let (status, error) = match self {
                Self::Success(_) => ("success", None),
                Self::Fallback => ("configured_fallback", Some("http_error")),
                Self::Failure(code) => ("failed", Some(*code)),
            };
            let mut attempt =
                json!({"started_at":started,"finished_at":finished.max(started),"status":status});
            if let Some(scope) = scope {
                attempt["scope"] = scope.clone();
            }
            if let Some(error) = error {
                attempt["error_code"] = error.into();
            }
            snapshot["last_attempt"] = attempt;
        }
        if let Self::Success(ids) = self
            && time(&snapshot["success_started_at"]).is_none_or(|t| t < started)
        {
            snapshot["models"] = json!(ids);
            snapshot["fetched_at"] = json!(finished.max(started));
            snapshot["success_started_at"] = json!(started);
            snapshot["scope"] = json!(scope);
            return true;
        }
        latest
    }
}

pub(in crate::accounts) fn entry_id(item: &Value) -> Option<String> {
    Entry::deserialize(item).ok().map(|e| e.id())
}
