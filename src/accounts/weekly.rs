//! Dashboard-safe data derived from an envelope. Never copy arbitrary strings into the projection.
use crate::auth::keys::Keys;
use axum::http::HeaderMap;
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::{SqliteConnection, SqlitePool};

pub(crate) const WEEK_US: i64 = 7 * 86400 * 1_000_000;

#[derive(Deserialize, Serialize, Debug, Clone)]
pub(crate) struct Sample {
    pub pct: f64,
    pub reset: Option<i64>,
    pub observed: Option<i64>,
    pub source: String,
}
impl Sample {
    pub fn fresh(&self, now: i64) -> bool {
        self.reset.map_or_else(
            || self.observed.is_some_and(|t| t >= now - WEEK_US),
            |t| t > now,
        )
    }
    pub fn window(&self) -> Option<(i64, i64)> {
        let end = self.observed?;
        let start = self.reset.unwrap_or(end).checked_sub(WEEK_US)?;
        DateTime::from_timestamp_micros(start)?;
        (self.pct > 0. && start < end).then_some((start, end))
    }
}

#[derive(Deserialize, Serialize, Default)]
pub(crate) struct Projection {
    pub profit_sort_percent: Option<f64>,
    pub samples: Vec<Sample>,
    pub model_resets: Vec<i64>,
    pub fable: Option<i64>,
}

fn secs(t: i64) -> Option<i64> {
    t.checked_mul(1_000_000)
        .filter(|n| DateTime::from_timestamp_micros(*n).is_some())
}
fn micros(v: &Value) -> Option<i64> {
    if let Some(s) = v.as_str() {
        return DateTime::parse_from_rfc3339(s.trim())
            .ok()
            .map(|t| t.timestamp_micros());
    }
    v.as_i64()
        .or_else(|| v.as_f64().map(|n| n as i64))
        .and_then(secs)
}
fn nonnegative(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|x| x.is_finite() && *x >= 0.)
}
fn source(s: Option<&str>) -> &'static str {
    match s {
        Some("anthropic_passive") => "anthropic_passive",
        Some("openai_passive") => "openai_passive",
        Some("grok_passive") => "grok_passive",
        Some("ollama_passive") => "ollama_passive",
        _ => "passive_response",
    }
}
pub(super) fn project(extra: Option<&Map<String, Value>>, updated: &str) -> Projection {
    let mut p = Projection::default();
    let Some(extra) = extra else { return p };
    let val = |s: &str| extra.get(s).unwrap_or(&Value::Null);
    // The profit SQL ranks the first unsigned decimal, even after a sample expires.
    let sortable = |v: &Value| match v {
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite() && *n >= 0.0),
        Value::String(s) => {
            let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            let valid = s
                .split_once('.')
                .map_or_else(|| digits(s), |(a, b)| digits(a) && digits(b));
            valid
                .then(|| s.parse::<f64>().ok())
                .flatten()
                .filter(|n| n.is_finite())
        }
        _ => None,
    };
    p.profit_sort_percent = sortable(&val("passive_weekly_quota")["used_percent"])
        .or_else(|| sortable(val("passive_usage_7d_utilization")).map(|n| n * 100.0))
        .or_else(|| sortable(val("codex_7d_used_percent")))
        .or_else(|| sortable(&val("grok_billing_snapshot")["usage_percent"]))
        .or_else(|| sortable(&val("grok_billing_snapshot")["used_percent"]))
        .or_else(|| {
            sortable(&val("ollama_cloud_usage_snapshot")["data"]["seven_day"]["used_percent"])
        });
    let mut add =
        |used: Option<f64>, reset: &Value, observed: Option<i64>, label: &str, canonical: bool| {
            if let Some(pct) = used
                && (observed.is_some() || canonical)
            {
                p.samples.push(Sample {
                    pct: pct.min(100.),
                    reset: micros(reset),
                    observed,
                    source: label.to_owned(),
                });
            }
        };
    let n = val("passive_weekly_quota");
    add(
        nonnegative(&n["used_percent"]),
        &n["reset_at"],
        micros(&n["observed_at"]),
        source(n["source"].as_str()),
        true,
    );
    add(
        nonnegative(val("passive_usage_7d_utilization")).map(|x| x * 100.),
        val("passive_usage_7d_reset"),
        micros(val("passive_usage_sampled_at")),
        "anthropic_passive",
        false,
    );
    add(
        nonnegative(val("codex_7d_used_percent")),
        val("codex_7d_reset_at"),
        micros(val("codex_usage_updated_at")).or_else(|| {
            DateTime::parse_from_rfc3339(updated)
                .ok()
                .map(|t| t.timestamp_micros())
        }),
        "openai_passive",
        false,
    );
    let g = val("grok_billing_snapshot");
    add(
        nonnegative(&g["usage_percent"]).or_else(|| nonnegative(&g["used_percent"])),
        &g["period_end"],
        micros(&g["updated_at"]),
        "grok_passive",
        false,
    );
    let o = val("ollama_cloud_usage_snapshot");
    let w = &o["data"]["seven_day"];
    add(
        nonnegative(&w["used_percent"]),
        &w["reset_at"],
        micros(&o["fetched_at"]),
        "ollama_passive",
        false,
    );
    if let Some(models) = val("model_rate_limits").as_object() {
        for (model, entry) in models {
            if let Some(t) = micros(&entry["rate_limit_reset_at"]) {
                if model == "claude-fable-5" {
                    p.fable = Some(t)
                } else {
                    p.model_resets.push(t)
                }
            }
        }
    }
    p
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    id: &str,
    extra: Option<&Map<String, Value>>,
    updated: &str,
) -> Result<(), sqlx::Error> {
    let value = serde_json::to_string(&project(extra, updated))
        .map_err(|e| sqlx::Error::Encode(e.into()))?;
    sqlx::query("UPDATE upstream_account_data SET quota_projection=? WHERE account_id=?")
        .bind(value)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}
pub(crate) async fn backfill(pool: &SqlitePool, keys: &Keys) -> Result<(), sqlx::Error> {
    let mut cursor = String::new();
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let rows:Vec<(String,Vec<u8>,String)>=sqlx::query_as("SELECT account_id,envelope,updated_at FROM upstream_account_data WHERE json_type(quota_projection,'$.profit_sort_percent') IS NULL AND account_id>? ORDER BY account_id LIMIT 16").bind(&cursor).fetch_all(&mut *tx).await?;
        if rows.is_empty() {
            tx.commit().await?;
            break;
        }
        for (id, envelope, updated) in rows {
            // Corrupt rows remain unprojected. Only reads depending on them fail closed.
            if let Ok(data) = super::crypto::open(keys, &id, &envelope) {
                save(&mut tx, &id, data.extra.as_ref(), &updated).await?;
            }
            cursor = id;
        }
        tx.commit().await?;
    }
    Ok(())
}

pub(crate) fn headers(h: &HeaderMap) -> Option<(f64, Option<i64>)> {
    let read = |s: &str| h.get(s)?.to_str().ok();
    let util: f64 = read("anthropic-ratelimit-unified-7d-utilization")?
        .parse()
        .ok()?;
    if !util.is_finite() || util < 0. {
        return None;
    }
    let reset = read("anthropic-ratelimit-unified-7d-reset")
        .and_then(|s| s.parse::<i64>().ok())
        .and_then(|v| secs(if v > 100_000_000_000 { v / 1000 } else { v }));
    Some((util.min(1.) * 100., reset))
}
pub(crate) async fn observe(
    pool: &SqlitePool,
    id: &str,
    now: i64,
    (pct, reset): (f64, Option<i64>),
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO account_weekly_observation(account_id,used_percent,observed_us,reset_us) VALUES(?,?,?,?) ON CONFLICT(account_id) DO UPDATE SET used_percent=excluded.used_percent,observed_us=excluded.observed_us,reset_us=excluded.reset_us WHERE excluded.observed_us>=observed_us").bind(id).bind(pct).bind(now).bind(reset).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stale_and_missing_timestamps_have_distinct_fallback_rules() {
        let now = 1_800_000_000;
        let extra = json!({"passive_weekly_quota":{"used_percent":"NaN"},
            "passive_usage_7d_utilization":0.5,"passive_usage_7d_reset":now+60,
            "codex_7d_used_percent":0.0125,"codex_7d_reset_at":now,
            "grok_billing_snapshot":{"used_percent":2,"updated_at":now-604801},
            "ollama_cloud_usage_snapshot":{"data":{"seven_day":{"used_percent":"101"}},"fetched_at":now-604800}});
        let p = project(extra.as_object(), "2026-01-01T00:00:00Z");
        let s = p.samples.iter().find(|s| s.fresh(now * 1_000_000)).unwrap();
        assert_eq!(s.source, "ollama_passive");
        assert_eq!(s.pct, 100.);
        assert!(p.samples.iter().all(|s| !s.fresh((now + 1) * 1_000_000)));
        let canonical = json!({"passive_weekly_quota":{"used_percent":5,"reset_at":now+60}});
        let p = project(canonical.as_object(), "");
        assert!(p.samples[0].fresh(now * 1_000_000));
        assert!(p.samples[0].window().is_none());
    }

    #[test]
    fn missing_or_invalid_header_cannot_replace_last_good_observation() {
        let mut h = HeaderMap::new();
        h.insert(
            "anthropic-ratelimit-unified-7d-reset",
            "1800000000000".parse().unwrap(),
        );
        assert_eq!(headers(&h), None);
        for x in ["NaN", "1e999", "-1", "bad"] {
            h.insert(
                "anthropic-ratelimit-unified-7d-utilization",
                x.parse().unwrap(),
            );
            assert_eq!(headers(&h), None);
        }
        h.insert(
            "anthropic-ratelimit-unified-7d-utilization",
            "0".parse().unwrap(),
        );
        assert_eq!(headers(&h), Some((0., Some(1_800_000_000_000_000))));
    }
}
