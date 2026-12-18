use super::{BAD, Fields};
use crate::groups::{Error, Result, fixed};
use serde_json::{Value, json};

const PRICES: &[&str] = &[
    "image_price_1k",
    "image_price_2k",
    "image_price_4k",
    "video_price_480p",
    "video_price_720p",
    "video_price_1080p",
    "web_search_price_per_call",
    "search_price_per_1k",
    "audio_realtime_price_per_min",
    "audio_tts_price_per_million_chars",
    "audio_stt_price_per_hour",
];

pub(super) fn profit(req: &mut Fields, operator: &mut Value, platform: &str) -> Result<()> {
    if let Some(v) = super::take::<bool>(req, "profit_control_enabled")? {
        operator["profit_control_enabled"] = json!(v);
    }
    let supported = platform == "openai";
    let active = supported && operator["profit_control_enabled"] == true;
    let mut sum = 0;
    for k in ["profit_min_margin", "profit_safety_buffer"] {
        let input = super::take::<serde_json::Number>(req, k)?;
        let ratio = input
            .as_ref()
            .or_else(|| operator[k].as_number())
            .ok_or(Error::Data)?;
        let v = fixed::units(ratio.as_str(), 4).map_err(|_| BAD)?;
        let valid = (0..10000).contains(&v);
        if active && !valid {
            return Err(Error::UpdateService);
        }
        let units = if supported && valid { v } else { 0 };
        sum += units;
        operator[k] = json!(fixed::number(units, 4));
    }
    if active && sum >= 10000 {
        return Err(Error::UpdateService);
    }
    operator["profit_control_enabled"] = json!(active);
    Ok(())
}

fn limit(v: Value) -> Result<Option<i128>> {
    let raw = match &v {
        Value::Null => return Ok(None),
        Value::String(s) if s.trim().is_empty() => return Ok(None),
        Value::String(s) => s.trim(),
        Value::Number(n) => n.as_str(),
        _ => return Err(BAD),
    };
    Ok(Some(fixed::units(raw, 8).map_err(|_| BAD)?))
}
fn configured(n: i128) -> Value {
    if n < 0 {
        Value::Null
    } else {
        json!(fixed::number(n, 8))
    }
}

pub(super) fn merge(req: &mut Fields, config: &mut Value) -> Result<()> {
    for (points, usd) in [
        ("daily_limit_points", "daily_limit_usd"),
        ("weekly_limit_points", "weekly_limit_usd"),
        ("monthly_limit_points", "monthly_limit_usd"),
    ] {
        let a = req.remove(points).map(limit).transpose()?;
        let b = req.remove(usd).map(limit).transpose()?;
        if a.is_some() && b.is_some() && a != b {
            return Err(Error::BadUpdate(match points {
                "daily_limit_points" => {
                    "daily_limit_points conflicts with legacy field daily_limit_usd"
                }
                "weekly_limit_points" => {
                    "weekly_limit_points conflicts with legacy field weekly_limit_usd"
                }
                _ => "monthly_limit_points conflicts with legacy field monthly_limit_usd",
            }));
        }
        // The legacy HTTP adapter passes a pointer to zero for an explicit null.
        if let Some(v) = a.or(b) {
            config[usd] = configured(v.unwrap_or(0));
        }
    }
    for &key in PRICES {
        if let Some(v) = req.remove(key).filter(|v| !v.is_null()) {
            let n = v.as_number().ok_or(BAD)?;
            config[key] = configured(fixed::units(n.as_str(), 8).map_err(|_| BAD)?);
        }
    }
    Ok(())
}
