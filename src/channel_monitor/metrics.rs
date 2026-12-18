use super::Error;
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub(super) type Histogram = BTreeMap<i64, i64>;
pub(super) fn ratio(n: i64, d: i64) -> f64 {
    if d > 0 { n as f64 / d as f64 } else { 0.0 }
}
fn latency(sum: i64, count: i64, bins: Option<&Histogram>, admin: bool) -> Value {
    let percentile = |p: i64| -> Option<i64> {
        let bins = bins?;
        let total: i128 = bins.values().map(|n| i128::from(*n)).sum();
        if total <= 0 {
            return None;
        }
        let target = (total * i128::from(p) + 99) / 100;
        let mut seen = 0i128;
        for (&bound, &n) in bins {
            seen += i128::from(n);
            if seen >= target {
                return Some(bound);
            }
        }
        None
    };
    json!({"sample_count":if admin{count}else{0},"avg_ms":(count>0).then(||ratio(sum,count)),
        "p50_ms":percentile(50),"p90_ms":percentile(90),"p95_ms":percentile(95)})
}

#[derive(Default, sqlx::FromRow)]
pub(super) struct Counts {
    pub(super) success: i64,
    pub(super) errors: i64,
    pub(super) input: i64,
    pub(super) output: i64,
    pub(super) creation: i64,
    pub(super) reads: i64,
    pub(super) ttft_sum: i64,
    pub(super) ttft_count: i64,
    pub(super) duration_sum: i64,
    pub(super) duration_count: i64,
}

#[derive(Clone, Copy)]
pub(super) struct Viewer {
    pub admin: bool,
    pub hide_tp: bool,
}
impl Counts {
    pub fn render(
        &self,
        minutes: f64,
        ignored: i64,
        ttft: Option<&Histogram>,
        duration: Option<&Histogram>,
        viewer: Viewer,
    ) -> Result<Value, Error> {
        let volume = |n: i64| if viewer.admin { n } else { 0 };
        let throughput = |n: i64| {
            if viewer.hide_tp {
                0.0
            } else {
                n as f64 / minutes
            }
        };
        let requests = self
            .success
            .checked_add(self.errors)
            .ok_or(Error::Storage)?;
        let denom = self
            .input
            .checked_add(self.creation)
            .and_then(|v| v.checked_add(self.reads))
            .ok_or(Error::Storage)?;
        let tokens = denom.checked_add(self.output).ok_or(Error::Storage)?;
        let counted = self.errors.saturating_sub(ignored.max(0)).max(0);
        Ok(
            json!({"success_requests":volume(self.success),"error_requests":volume(self.errors),"request_count":volume(requests),
            "input_tokens":volume(self.input),"output_tokens":volume(self.output),"cache_creation_tokens":volume(self.creation),
            "cache_read_tokens":volume(self.reads),"token_count":volume(tokens),"rpm":throughput(requests),"tpm":throughput(tokens),
            "error_rate":ratio(counted,requests),"success_rate":ratio(self.success,requests),"cache_rate":ratio(self.reads,denom),
            "cache_rate_numerator":volume(self.reads),"cache_rate_denominator":volume(denom),
            "ttft":latency(self.ttft_sum,self.ttft_count,ttft,viewer.admin),
            "duration":latency(self.duration_sum,self.duration_count,duration,viewer.admin)}),
        )
    }
}
