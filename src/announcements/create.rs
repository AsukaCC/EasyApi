use super::{AdminCredential, ItemError, repo};
use crate::Store;
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

const INVALID_TARGET: ItemError = ItemError::Invalid(
    "ANNOUNCEMENT_INVALID_TARGET",
    "invalid announcement targeting rules",
);
const INVALID_TIME: ItemError = ItemError::Invalid(
    "ANNOUNCEMENT_TIME_RANGE_INVALID",
    "starts_at must be before ends_at",
);

#[derive(Default, Deserialize)]
pub(super) struct Request {
    title: Option<String>,
    content: Option<String>,
    status: Option<String>,
    notify_mode: Option<String>,
    starts_at: Option<i64>,
    ends_at: Option<i64>,
    targeting: Option<Targeting>,
}

#[derive(Default, Deserialize)]
pub(super) struct Targeting {
    any_of: Option<Vec<Group>>,
}
#[derive(Deserialize)]
struct Group {
    all_of: Option<Vec<Condition>>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Condition {
    #[serde(rename = "type")]
    kind: String,
    operator: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    group_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    level_tier_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    levels: Option<Vec<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<serde_json::Number>,
}

fn ids(input: Option<Vec<String>>, tier: bool) -> Result<Option<Vec<String>>, ItemError> {
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for raw in input.unwrap_or_default() {
        let id = raw.trim();
        if id.is_empty() || (tier && uuid::Uuid::parse_str(id).is_err()) {
            return Err(INVALID_TARGET);
        }
        if seen.insert(id.to_owned()) {
            ids.push(id.to_owned());
        }
    }
    Ok((!ids.is_empty()).then_some(ids))
}

impl Condition {
    fn normalize(mut self) -> Result<Self, ItemError> {
        self.kind = self.kind.trim().to_owned();
        self.operator = self.operator.trim().to_owned();
        self.user_ids = ids(self.user_ids, false)?;
        self.group_ids = ids(self.group_ids, false)?;
        self.level_tier_ids = ids(self.level_tier_ids, true)?;
        let mut levels = self.levels.take().unwrap_or_default();
        if levels.iter().any(|n| !(1..=3).contains(n)) {
            return Err(INVALID_TARGET);
        }
        let mut seen = HashSet::new();
        levels.retain(|n| seen.insert(*n));
        self.levels = (!levels.is_empty()).then_some(levels);
        if let Some(value) = &self.value {
            let n = value
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or(INVALID_TARGET)?;
            if n == 0.0 {
                self.value = None;
            }
        }
        let valid = match (self.kind.as_str(), self.operator.as_str()) {
            ("user", "in") => self.user_ids.is_some(),
            ("subscription", "in") => self.group_ids.is_some(),
            ("level", "in") => self.level_tier_ids.is_some() || self.levels.is_some(),
            ("balance", "lt" | "lte" | "gt" | "gte" | "eq") => true,
            _ => false,
        };
        valid.then_some(self).ok_or(INVALID_TARGET)
    }
}

impl Targeting {
    pub(super) fn matches(
        &self,
        user: &str,
        balance: f64,
        subscriptions: &HashSet<String>,
        tier: Option<&str>,
    ) -> bool {
        let groups = self.any_of.as_deref().unwrap_or_default();
        groups.is_empty()
            || groups.iter().any(|g| {
                let conditions = g.all_of.as_deref().unwrap_or_default();
                !conditions.is_empty()
                    && conditions
                        .iter()
                        .all(|c| match (c.kind.as_str(), c.operator.as_str()) {
                            ("user", "in") => c.user_ids.iter().flatten().any(|id| id == user),
                            ("subscription", "in") => c
                                .group_ids
                                .iter()
                                .flatten()
                                .any(|id| subscriptions.contains(id)),
                            ("level", "in") => c
                                .level_tier_ids
                                .iter()
                                .flatten()
                                .any(|id| Some(id.as_str()) == tier),
                            ("balance", op) => {
                                let threshold = c
                                    .value
                                    .as_ref()
                                    .map_or(Some(0.), serde_json::Number::as_f64);
                                threshold.is_some_and(|v| match op {
                                    "gt" => balance > v,
                                    "gte" => balance >= v,
                                    "lt" => balance < v,
                                    "lte" => balance <= v,
                                    "eq" => balance == v,
                                    _ => false,
                                })
                            }
                            _ => false,
                        })
            })
    }
    fn normalize(self) -> Result<Value, ItemError> {
        let groups = self.any_of.unwrap_or_default();
        if groups.is_empty() {
            return Ok(json!({}));
        }
        if groups.len() > 50 {
            return Err(INVALID_TARGET);
        }
        let mut result = Vec::new();
        for group in groups {
            let rules = group.all_of.unwrap_or_default();
            if !(1..=50).contains(&rules.len()) {
                return Err(INVALID_TARGET);
            }
            let normalized = rules
                .into_iter()
                .map(Condition::normalize)
                .collect::<Result<Vec<_>, _>>()?;
            result.push(json!({"all_of":normalized}));
        }
        Ok(json!({"any_of":result}))
    }
}

pub(super) struct Announcement {
    pub title: String,
    pub content: String,
    pub status: String,
    pub mode: String,
    pub starts: Option<i64>,
    pub ends: Option<i64>,
    pub targeting: Value,
}

fn time(seconds: Option<i64>) -> Result<Option<i64>, ItemError> {
    seconds
        .filter(|n| *n > 0)
        .map(|n| {
            if n <= 253402300799 {
                Ok(n * 1_000_000)
            } else {
                Err(INVALID_TIME)
            }
        })
        .transpose()
}

fn required(raw: Option<String>, field: &str) -> Result<String, ItemError> {
    raw.filter(|v|!v.is_empty()).ok_or_else(|| ItemError::Input(format!("Key: 'CreateAnnouncementRequest.{field}' Error:Field validation for '{field}' failed on the 'required' tag")))
}

fn title(text: String) -> Result<String, ItemError> {
    let text = text.trim();
    if text.is_empty() || text.len() > 200 {
        return Err(ItemError::Invalid(
            "ANNOUNCEMENT_TITLE_INVALID",
            "announcement title is invalid",
        ));
    }
    Ok(text.to_owned())
}

fn content(text: String) -> Result<String, ItemError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ItemError::Invalid(
            "ANNOUNCEMENT_CONTENT_REQUIRED",
            "announcement content is required",
        ));
    }
    Ok(text.to_owned())
}

fn validate_enums(
    status: Option<&str>,
    mode: Option<&str>,
    request: &str,
) -> Result<(), ItemError> {
    for (field, valid) in [
        (
            "Status",
            matches!(status, None | Some("draft" | "active" | "archived")),
        ),
        (
            "NotifyMode",
            matches!(mode, None | Some("silent" | "banner" | "popup")),
        ),
    ] {
        if !valid {
            return Err(ItemError::Input(format!(
                "Key: '{request}.{field}' Error:Field validation for '{field}' failed on the 'oneof' tag"
            )));
        }
    }
    Ok(())
}

fn update_time(value: i64) -> Result<Option<i64>, ItemError> {
    // Unix seconds corresponding to JSON years 0000 through 9999.
    if !(-62167219200..=253402300799).contains(&value) {
        return Err(INVALID_TIME);
    }
    Ok((value != 0).then_some(value * 1_000_000))
}

impl Request {
    fn normalize(self) -> Result<Announcement, ItemError> {
        let raw_title = required(self.title, "Title")?;
        let raw_content = required(self.content, "Content")?;
        let status = self
            .status
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "draft".into());
        let mode = self
            .notify_mode
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "silent".into());
        validate_enums(Some(&status), Some(&mode), "CreateAnnouncementRequest")?;
        let starts = time(self.starts_at)?;
        let ends = time(self.ends_at)?;
        let title = title(raw_title)?;
        let content = content(raw_content)?;
        let (targeting, starts, ends) = if mode == "silent" {
            (json!({}), None, None)
        } else {
            let targeting = self.targeting.unwrap_or_default().normalize()?;
            if starts.zip(ends).is_some_and(|(s, e)| s >= e) {
                return Err(INVALID_TIME);
            }
            (targeting, starts, ends)
        };
        Ok(Announcement {
            title,
            content,
            status,
            mode,
            targeting,
            starts,
            ends,
        })
    }

    pub(super) fn apply(self, mut item: Announcement) -> Result<Announcement, ItemError> {
        if let Some(v) = self.title {
            item.title = title(v)?;
        }
        if let Some(v) = self.content {
            item.content = content(v)?;
        }
        if let Some(v) = self.status {
            item.status = v;
        }
        if let Some(v) = self.notify_mode {
            item.mode = v;
        }
        if let Some(v) = self.starts_at {
            item.starts = update_time(v)?;
        }
        if let Some(v) = self.ends_at {
            item.ends = update_time(v)?;
        }
        if item.mode == "silent" {
            item.targeting = json!({});
            item.starts = None;
            item.ends = None;
        } else {
            if let Some(target) = self.targeting {
                item.targeting = target.normalize()?;
            }
            if item.starts.zip(item.ends).is_some_and(|(a, b)| a >= b) {
                return Err(INVALID_TIME);
            }
        }
        Ok(item)
    }
}

pub(super) async fn update(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    data: Result<Json<Request>, JsonRejection>,
) -> Result<Json<Value>, ItemError> {
    let id = super::announcement_id(&raw)?;
    let patch = data
        .map_err(|_| ItemError::Input("invalid announcement payload".into()))?
        .0;
    validate_enums(
        patch.status.as_deref(),
        patch.notify_mode.as_deref(),
        "UpdateAnnouncementRequest",
    )?;
    for value in [patch.starts_at, patch.ends_at].into_iter().flatten() {
        update_time(value)?;
    }
    let saved = repo::update(&store, &actor, &id, patch).await?;
    Ok(Json(json!({"code":0,"message":"success","data":saved})))
}

pub(super) async fn handler(
    State(store): State<Store>,
    actor: AdminCredential,
    data: Result<Json<Request>, JsonRejection>,
) -> Result<Json<Value>, ItemError> {
    let item = data
        .map_err(|_| ItemError::Input("invalid announcement payload".into()))?
        .0
        .normalize()?;
    let saved = repo::create(&store, &actor, &item).await?;
    Ok(Json(json!({"code":0,"message":"success","data":saved})))
}
