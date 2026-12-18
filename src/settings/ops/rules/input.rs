use serde_json::Value;

const METRICS: [&str; 16] = [
    "success_rate",
    "error_rate",
    "upstream_error_rate",
    "cpu_usage_percent",
    "memory_usage_percent",
    "concurrency_queue_depth",
    "group_available_accounts",
    "group_available_ratio",
    "group_rate_limit_ratio",
    "account_rate_limited_count",
    "account_error_count",
    "account_error_ratio",
    "account_temp_unscheduled_count",
    "overload_account_count",
    "proxy_expired_count",
    "proxy_expiring_soon_count",
];
pub(super) struct Rule {
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub severity: String,
    pub metric_type: String,
    pub operator: String,
    pub threshold: f64,
    pub window_minutes: i64,
    pub sustained_minutes: i64,
    pub cooldown_minutes: i64,
    pub notify_email: bool,
    pub filters: Option<String>,
}

impl Rule {
    pub fn parse(raw: Value) -> Result<Self, String> {
        let obj = raw.as_object().ok_or(if raw.is_null() {
            "invalid request body"
        } else {
            "Invalid request body"
        })?;
        for key in ["name", "metric_type", "operator", "threshold"] {
            if !obj.contains_key(key) {
                return Err(format!("{key} is required"));
            }
        }
        let required = |key| {
            obj[key]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("{key} is required"))
        };
        let name = required("name")?.to_owned();
        let metric_type = required("metric_type")?;
        if !METRICS.contains(&metric_type) {
            return Err(format!(
                "metric_type must be one of: {}",
                METRICS.join(", ")
            ));
        }
        let operator = required("operator")?;
        if !matches!(operator, ">" | "<" | ">=" | "<=" | "==" | "!=") {
            return Err("operator must be one of: >, <, >=, <=, ==, !=".into());
        }
        let threshold = if obj["threshold"].is_null() {
            0.0
        } else {
            obj["threshold"]
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or("threshold must be a number")?
        };
        let percent = metric_type.ends_with("_rate")
            || metric_type.ends_with("_percent")
            || metric_type.ends_with("_ratio");
        if percent && !(0.0..=100.0).contains(&threshold) {
            return Err(format!(
                "threshold must be between 0 and 100 for metric_type {metric_type}"
            ));
        }
        if threshold < 0.0 {
            return Err("threshold must be >= 0".into());
        }
        let text = |key| match obj.get(key) {
            None | Some(Value::Null) => Some(""),
            Some(v) => v.as_str(),
        };
        let severity = text("severity")
            .ok_or("severity must be a string")?
            .trim()
            .to_uppercase();
        let severity = match severity.as_str() {
            "" => "P2",
            s @ ("P0" | "P1" | "P2" | "P3") => s,
            _ => return Err("severity must be one of: P0, P1, P2, P3".into()),
        };
        let boolean = |key| match obj.get(key) {
            None => Ok(true),
            Some(Value::Null) => Ok(false),
            Some(v) => v
                .as_bool()
                .ok_or_else(|| format!("{key} must be a boolean")),
        };
        let enabled = boolean("enabled")?;
        let notify_email = boolean("notify_email")?;
        let minutes = |key, default| match obj.get(key) {
            None => Ok(default),
            Some(Value::Null) => Ok(0),
            Some(v) => v
                .as_i64()
                .ok_or_else(|| format!("{key} must be an integer")),
        };
        let window_minutes = minutes("window_minutes", 1)?;
        if !matches!(window_minutes, 1 | 5 | 60) {
            return Err("window_minutes must be one of: 1, 5, 60".into());
        }
        let sustained_minutes = minutes("sustained_minutes", 1)?;
        if !(1..=1440).contains(&sustained_minutes) {
            return Err("sustained_minutes must be between 1 and 1440".into());
        }
        let cooldown_minutes = minutes("cooldown_minutes", 0)?;
        if !(0..=1440).contains(&cooldown_minutes) {
            return Err("cooldown_minutes must be between 0 and 1440".into());
        }
        text("id").ok_or("Invalid request body")?;
        for key in ["created_at", "updated_at", "last_triggered_at"] {
            if let Some(v) = obj.get(key).filter(|v| !v.is_null()) {
                chrono::DateTime::parse_from_rfc3339(v.as_str().ok_or("Invalid request body")?)
                    .map_err(|_| "Invalid request body")?;
            }
        }
        let filters = match obj.get("filters") {
            None | Some(Value::Null) => None,
            Some(v @ Value::Object(_)) => Some(v.to_string()),
            _ => return Err("Invalid request body".into()),
        };
        Ok(Self {
            name,
            description: text("description")
                .ok_or("Invalid request body")?
                .trim()
                .into(),
            enabled,
            severity: severity.into(),
            metric_type: metric_type.into(),
            operator: operator.into(),
            threshold,
            window_minutes,
            sustained_minutes,
            cooldown_minutes,
            notify_email,
            filters,
        })
    }
}
