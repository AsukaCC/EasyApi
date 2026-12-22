use super::{BAD, Fields};
use crate::groups::{Error, Result, fixed};
use serde_json::{Value, json};

const PRICES: &[&str] = &[
    "video_price_480p",
    "video_price_720p",
    "video_price_1080p",
    "search_price_per_1k",
    "audio_realtime_price_per_min",
    "audio_tts_price_per_million_chars",
    "audio_stt_price_per_hour",
];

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
