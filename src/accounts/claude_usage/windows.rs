use super::super::dto::Object;
use chrono::{DateTime, FixedOffset, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawWindow {
    utilization: Option<f64>,
    resets_at: Option<String>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Report {
    five_hour: Option<RawWindow>,
    seven_day: Option<RawWindow>,
    seven_day_sonnet: Option<RawWindow>,
    seven_day_overage_included: Option<RawWindow>,
    limits: Option<Vec<Limit>>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Limit {
    kind: Option<String>,
    group: Option<String>,
    percent: Option<f64>,
    resets_at: Option<String>,
    scope: Value,
}
#[derive(Clone, Default)]
pub(super) struct Window {
    pub percent: f64,
    pub reset: Option<DateTime<FixedOffset>>,
}
impl From<RawWindow> for Window {
    fn from(raw: RawWindow) -> Self {
        Self {
            percent: raw.utilization.unwrap_or_default(),
            reset: raw
                .resets_at
                .and_then(|s| DateTime::parse_from_rfc3339(&s).ok()),
        }
    }
}
impl Window {
    fn view(&self, now: DateTime<Utc>) -> Value {
        let remaining = self
            .reset
            .map(|t| t.signed_duration_since(now).num_seconds())
            .unwrap_or_default();
        json!({"utilization":self.percent,"resets_at":self.reset,"remaining_seconds":remaining})
    }
}

#[derive(Clone)]
pub(super) struct Windows {
    pub five: Window,
    week: Option<Window>,
    sonnet: Option<Window>,
    pub fable: Option<Window>,
}
impl Report {
    pub(super) fn windows(self) -> Windows {
        let optional = |w: Option<RawWindow>| {
            w.filter(|w| w.resets_at.as_deref().is_some_and(|s| !s.is_empty()))
                .map(Window::from)
        };
        let fable = optional(self.seven_day_overage_included).or_else(|| {
            self.limits
                .unwrap_or_default()
                .into_iter()
                .find_map(|limit| {
                    if limit.kind.as_deref() != Some("weekly_scoped")
                        || limit.group.as_deref() != Some("weekly")
                        || limit.scope["model"]["display_name"] != "Fable"
                        || !limit.scope["surface"].is_null()
                    {
                        return None;
                    }
                    Some(Window {
                        percent: limit.percent.filter(|p| *p >= 0.)?,
                        reset: Some(DateTime::parse_from_rfc3339(&limit.resets_at?).ok()?),
                    })
                })
        });
        Windows {
            five: self.five_hour.unwrap_or_default().into(),
            week: optional(self.seven_day),
            sonnet: optional(self.seven_day_sonnet),
            fable,
        }
    }
}
impl Windows {
    pub(super) fn view(&self, now: DateTime<Utc>) -> Value {
        let mut info = json!({"updated_at":now,"five_hour":self.five.view(now)});
        for (key, window) in [
            ("seven_day", &self.week),
            ("seven_day_sonnet", &self.sonnet),
            ("seven_day_fable", &self.fable),
        ] {
            if let Some(window) = window {
                info[key] = window.view(now);
            }
        }
        info
    }
    pub(super) fn passive_updates(&self) -> Object {
        let mut result = Object::new();
        result.insert(
            "session_window_utilization".into(),
            (self.five.percent / 100.).into(),
        );
        for (prefix, window) in [
            ("passive_usage_7d", &self.week),
            ("passive_usage_7d_oi", &self.fable),
        ] {
            if let Some(window) = window {
                result.insert(
                    format!("{prefix}_utilization"),
                    (window.percent / 100.).into(),
                );
                if let Some(at) = window.reset {
                    result.insert(format!("{prefix}_reset"), at.timestamp().into());
                }
            }
        }
        result
    }
}
