use super::Thresholds;
use serde_json::{Value, json};

fn upper_band(value: f64, warning: f64, critical: f64) -> &'static str {
    if value >= critical {
        "critical"
    } else if value >= warning {
        "warning"
    } else {
        "healthy"
    }
}
impl Thresholds {
    pub(in crate::channel_monitor) fn health(
        &self,
        requests: i64,
        error_rate: f64,
        ttft: Option<i64>,
        ttft_count: i64,
        cache_rate: f64,
        cache_samples: i64,
    ) -> Value {
        let mut value = json!({"overall":"unknown","error_rate":"unknown","ttft":"unknown",
            "cache":"unknown","minimum_sample":self.minimum_sample,"thresholds":self});
        if requests < self.minimum_sample {
            return value;
        }
        let error_score = 100.0 * (1.0 - error_rate / self.critical_error_rate).clamp(0.0, 1.0);
        let mut weight = self.error_weight;
        let mut weighted = error_score * weight;
        value["error_rate_score"] = json!(error_score);
        value["error_rate"] = json!(upper_band(
            error_rate,
            self.warning_error_rate,
            self.critical_error_rate
        ));
        if let Some(ms) = ttft.filter(|_| ttft_count >= self.minimum_sample) {
            let target = self.target_ttft_ms as f64;
            let limit = if self.critical_ttft_ms > self.target_ttft_ms {
                self.critical_ttft_ms as f64
            } else {
                target * 2.4
            };
            let score = 100.0 * (1.0 - (ms as f64 - target) / (limit - target)).clamp(0.0, 1.0);
            value["ttft_score"] = json!(score);
            value["ttft"] = json!(upper_band(
                ms as f64,
                self.warning_ttft_ms as f64,
                self.critical_ttft_ms as f64
            ));
            weight += self.ttft_weight;
            weighted += score * self.ttft_weight;
        }
        if cache_samples >= self.minimum_sample {
            let score = if self.warning_cache_rate <= 0.0 && self.critical_cache_rate <= 0.0 {
                100.0
            } else {
                100.0 * cache_rate.clamp(0.0, 1.0)
            };
            value["cache_score"] = json!(score);
            value["cache"] = json!(if cache_rate < self.critical_cache_rate {
                "critical"
            } else if cache_rate < self.warning_cache_rate {
                "warning"
            } else {
                "healthy"
            });
            weight += self.cache_weight;
            weighted += score * self.cache_weight;
        }
        if weight > 0.0 {
            let score = weighted / weight;
            value["score"] = json!(score);
            value["overall"] = json!(if score >= 80.0 {
                "healthy"
            } else if score >= 50.0 {
                "warning"
            } else {
                "critical"
            });
        }
        value
    }
}
