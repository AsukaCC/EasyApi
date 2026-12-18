//! Read the three Live concurrency sets from the source copy without renewing a lease.
use super::Cache;
use anyhow::{Context, Result, ensure};
use redis::FromRedisValue;
use serde::Serialize;

pub(super) struct Lease<'a> {
    pub lease: &'a [u8],
    pub user: &'a [u8],
    pub api_key: &'a [u8],
    pub account: &'a [u8],
}

#[derive(Default, Serialize)]
pub(super) struct Evidence {
    open: Counts,
    closed: Counts,
}

impl Evidence {
    pub(super) fn for_controller(&mut self, controller: &[u8]) -> &mut Counts {
        if controller == b"closed" {
            &mut self.closed
        } else {
            &mut self.open
        }
    }
}

#[derive(Default, Serialize)]
pub(super) struct Counts {
    pub(super) missing_lease_id: u64,
    changed_or_expired_call: u64,
    absent: u64,
    partial: u64,
    stale: u64,
    fresh: u64,
    inconsistent_scores: u64,
}

type Fields = [Option<Vec<u8>>; 16];
type Reference = [Option<Vec<u8>>; 4];

pub(super) struct Sample {
    pub fields: Fields,
    pub ttl: i64,
    slots: Option<Vec<redis::Value>>,
}

impl Sample {
    pub(super) fn lease_deadline(&self, counts: &mut Counts, now_ms: i64) -> Result<Option<i64>> {
        let Some(replies) = &self.slots else {
            counts.changed_or_expired_call += 1;
            return Ok(None);
        };
        let mut scores = Vec::with_capacity(3);
        let mut until = i64::MAX;
        for pair in replies.chunks_exact(2) {
            let value: Option<Vec<u8>> = decode(&pair[0])?;
            if let Some(raw) = value {
                scores.push(
                    std::str::from_utf8(&raw)
                        .ok()
                        .and_then(|s| s.parse::<i64>().ok()),
                );
                let ttl: i64 = decode(&pair[1])?;
                if ttl != -1 {
                    until = until.min(
                        now_ms
                            .checked_add(ttl)
                            .context("invalid Live slot expiry")?,
                    );
                }
            }
        }
        let now = now_ms / 1000;
        match scores.as_slice() {
            [] => counts.absent += 1,
            [Some(a), Some(b), Some(c)] if a == b && b == c && (0..=now).contains(a) => {
                if *a <= now.saturating_sub(60) || until <= now_ms {
                    counts.stale += 1;
                } else {
                    counts.fresh += 1;
                    let deadline = a
                        .checked_add(60)
                        .and_then(|s| s.checked_mul(1000))
                        .context("invalid Live lease deadline")?;
                    return Ok(Some(until.min(deadline)));
                }
            }
            [_, _, _] => counts.inconsistent_scores += 1,
            _ => counts.partial += 1,
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_set_lifetime_bounds_the_shared_lease() -> Result<()> {
        for (ttl, expected) in [(0, None), (1, Some(100_001)), (-1, Some(105_000))] {
            let mut counts = Counts::default();
            let sample = Sample {
                fields: Default::default(),
                ttl: 5000,
                slots: Some(
                    [5000, ttl, 120_000]
                        .into_iter()
                        .flat_map(|t| {
                            [
                                redis::Value::BulkString(b"100".to_vec()),
                                redis::Value::Int(t),
                            ]
                        })
                        .collect(),
                ),
            };
            assert_eq!(sample.lease_deadline(&mut counts, 100_000)?, expected);
            assert_eq!(counts.stale, u64::from(expected.is_none()));
            assert_eq!(counts.fresh, u64::from(expected.is_some()));
        }
        Ok(())
    }
}

fn decode<T: FromRedisValue>(value: &redis::Value) -> Result<T> {
    T::from_redis_value(value)
        .ok()
        .context("invalid historical Live cache reply")
}

fn dimensions(reference: &Reference) -> Option<[&[u8]; 4]> {
    let [account, user, key, lease] = reference;
    let ids = [account.as_deref()?, user.as_deref()?, key.as_deref()?];
    if ids.iter().any(|id| {
        std::str::from_utf8(id)
            .ok()
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
            .is_none()
    }) {
        return None;
    }
    Some([
        ids[0],
        ids[1],
        ids[2],
        lease.as_deref().filter(|id| !id.is_empty())?,
    ])
}

// Discover only the ZSET addresses first. All exported fields, absolute
// deadlines and scores come from the subsequent single Redis transaction.
pub(super) async fn snapshot(cache: &mut Cache, keys: &[&str]) -> Result<(i64, Vec<Sample>)> {
    let mut discovery = redis::pipe();
    for key in keys {
        discovery
            .cmd("HMGET")
            .arg(*key)
            .arg(&["account_id", "user_id", "api_key_id", "lease_id"]);
    }
    let refs: Vec<Reference> = discovery
        .query_async(&mut cache.0)
        .await
        .ok()
        .context("cannot read historical Live slot references")?;
    ensure!(refs.len() == keys.len(), "incomplete Live slot references");
    let mut pipe = redis::pipe();
    pipe.atomic().cmd("TIME");
    for (key, reference) in keys.iter().zip(&refs) {
        pipe.cmd("HMGET").arg(*key).arg(&[
            "controller",
            "user_id",
            "api_key_id",
            "account_id",
            "created_at",
            "expires_at",
            "billing_snapshot",
            "group_id",
            "lease_id",
            "controller_owner",
            "call_id",
            "subscription_id",
            "model",
            "inbound_endpoint",
            "user_agent",
            "ip_address",
        ]);
        pipe.cmd("PTTL").arg(*key);
        if let Some([account, user, api_key, lease]) = dimensions(reference) {
            for (prefix, id) in super::slots::PREFIXES.iter().zip([account, user, api_key]) {
                let set = [prefix.as_bytes(), id].concat();
                pipe.cmd("ZSCORE")
                    .arg(&set)
                    .arg(lease)
                    .cmd("PTTL")
                    .arg(&set);
            }
        }
    }
    let replies: Vec<redis::Value> = pipe
        .query_async(&mut cache.0)
        .await
        .ok()
        .context("cannot read historical Live mappings and slots")?;
    let mut replies = replies.into_iter();
    let missing = "incomplete historical Live mappings and slots";
    let now_ms = super::redis_time_ms(decode(&replies.next().context(missing)?)?)?;
    let mut samples = Vec::with_capacity(keys.len());
    for reference in refs {
        let fields: Fields = decode(&replies.next().context(missing)?)?;
        let ttl: i64 = decode(&replies.next().context(missing)?)?;
        ensure!(ttl >= -2, "invalid historical Live mapping TTL");
        let slots = if dimensions(&reference).is_some() {
            let scores: Vec<_> = replies.by_ref().take(6).collect();
            ensure!(scores.len() == 6, "{missing}");
            reference
                .iter()
                .eq([&fields[3], &fields[1], &fields[2], &fields[8]])
                .then_some(scores)
        } else {
            None
        };
        samples.push(Sample { fields, ttl, slots });
    }
    ensure!(replies.next().is_none(), "unexpected historical Live reply");
    Ok((now_ms, samples))
}
