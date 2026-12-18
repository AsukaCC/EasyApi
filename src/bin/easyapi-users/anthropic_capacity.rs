//! Capture transient capacity only for native accounts present in the paired PostgreSQL snapshot.
mod bindings;
use super::{archive::open_copy, prompt_cache::Cache, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::{
    io::{Seek, SeekFrom},
    path::Path,
};
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Default, Serialize)]
pub(super) struct Audit {
    redis_supplied: bool,
    source_accounts: u64,
    redis_minute: Option<i64>,
    minute_counters: u64,
    binding_observations: u64,
    group_bindings: u64,
    session_buckets: u64,
    session_members: u64,
    expired_during_read: u64,
}

#[derive(Serialize, Deserialize)]
enum Record {
    Binding {
        account: Uuid,
        group: String,
        expires_ms: i64,
    },
    Minute {
        account: Uuid,
        minute: i64,
        requests: i64,
    },
    Bucket {
        account: Uuid,
        expires_ms: i64,
        count: i64,
    },
}

type Clock = (i64, i64);

fn millis((seconds, micros): Clock) -> Result<i64> {
    ensure!(
        seconds >= 0 && (0..1_000_000).contains(&micros),
        "invalid Redis clock"
    );
    seconds
        .checked_mul(1000)
        .and_then(|v| v.checked_add(micros / 1000))
        .context("invalid Redis timestamp")
}

struct Sample {
    now_ms: i64,
    bucket_ttl: i64,
    count: i64,
    rpm: Option<i64>,
}

async fn sample(cache: &mut Cache, key: &str, rpm: &str, minute: i64) -> Result<Sample> {
    for _ in 0..8 {
        let (before, bucket_ttl, count, raw, rpm_ttl, after): (
            Clock,
            i64,
            i64,
            Vec<u8>,
            i64,
            Clock,
        ) = redis::pipe()
            .atomic()
            .cmd("TIME")
            .cmd("PTTL")
            .arg(key)
            .cmd("ZCARD")
            .arg(key)
            .cmd("GETRANGE")
            .arg(rpm)
            .arg(0)
            .arg(20)
            .cmd("PTTL")
            .arg(rpm)
            .cmd("TIME")
            .query_async(&mut cache.0)
            .await
            .ok()
            .context("cannot snapshot native account capacity")?;
        let now_ms = millis(before)?;
        if millis(after)? != now_ms {
            continue;
        }
        ensure!(
            bucket_ttl == -2 || bucket_ttl >= 0,
            "session bucket lacks expiry"
        );
        let rpm = if rpm_ttl != -2 {
            // The fixed source sets a two-minute TTL on every increment.
            ensure!(
                rpm_ttl >= 0 && now_ms.saturating_add(rpm_ttl) / 60_000 > minute,
                "minute counter expires before minute end"
            );
            let n = std::str::from_utf8(&raw)
                .ok()
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|n| *n > 0)
                .context("invalid native account minute count")?;
            Some(n)
        } else {
            None
        };
        return Ok(Sample {
            now_ms,
            bucket_ttl,
            count,
            rpm,
        });
    }
    anyhow::bail!("cannot sample consistent account capacity expiry")
}

impl Stage {
    fn capacity_record(&mut self, index: u64, record: Record) -> Result<()> {
        self.write_frame(
            &format!("anthropic-capacity:{index}"),
            &serde_json::to_vec(&record)?,
        )
    }

    pub(super) async fn collect_anthropic_capacity(
        &mut self,
        pg: &mut PgConnection,
        cache: Option<&mut Cache>,
    ) -> Result<()> {
        let mut audit = Audit::default();
        if let Some(cache) = cache {
            audit.redis_supplied = true;
            let clock: Clock = redis::cmd("TIME")
                .query_async(&mut cache.0)
                .await
                .ok()
                .context("cannot read capacity snapshot time")?;
            let minute = millis(clock)? / 60_000;
            audit.redis_minute = Some(minute);
            let mut ids = sqlx::query_scalar::<_, String>(
                "SELECT id::text FROM public.accounts WHERE deleted_at IS NULL AND platform='anthropic'
                AND type IN ('oauth','setup-token') ORDER BY id",
            ).fetch(&mut *pg);
            while let Some(account) = ids.try_next().await? {
                let account = Uuid::parse_str(&account)?;
                audit.source_accounts += 1;
                let key = format!("session_limit:account:{account}");
                let snapshot =
                    sample(cache, &key, &format!("rpm:{account}:{minute}"), minute).await?;
                if let Some(requests) = snapshot.rpm {
                    self.capacity_record(
                        audit.minute_counters + audit.session_buckets,
                        Record::Minute {
                            account,
                            minute,
                            requests,
                        },
                    )?;
                    audit.minute_counters += 1;
                }
                if snapshot.bucket_ttl >= 0 && snapshot.count > 0 {
                    let offset = self.spool.stream_position()?;
                    self.capacity_record(
                        audit.minute_counters + audit.session_buckets,
                        Record::Bucket {
                            account,
                            count: snapshot.count,
                            expires_ms: snapshot
                                .now_ms
                                .checked_add(snapshot.bucket_ttl)
                                .context("invalid session expiry")?,
                        },
                    )?;
                    if self
                        .collect_capacity_members(cache, &key, &snapshot)
                        .await?
                    {
                        audit.session_buckets += 1;
                        audit.session_members += u64::try_from(snapshot.count)?;
                    } else {
                        // The key expired during pagination. Discard the partial encrypted bucket.
                        self.spool.set_len(offset)?;
                        self.spool.seek(SeekFrom::Start(offset))?;
                        audit.expired_during_read += 1;
                    }
                }
            }
            drop(ids);
            self.collect_capacity_bindings(pg, cache, &mut audit)
                .await?;
        }
        self.anthropic_capacity = Some(audit);
        Ok(())
    }

    async fn collect_capacity_members(
        &mut self,
        cache: &mut Cache,
        key: &str,
        snapshot: &Sample,
    ) -> Result<bool> {
        let mut start: i64 = 0;
        while start < snapshot.count {
            let end = start.saturating_add(15).min(snapshot.count - 1);
            let (time, count, members): (Clock, i64, Vec<(String, i64)>) = redis::pipe()
                .atomic()
                .cmd("TIME")
                .cmd("ZCARD")
                .arg(key)
                .cmd("ZRANGE")
                .arg(key)
                .arg(start)
                .arg(end)
                .arg("WITHSCORES")
                .query_async(&mut cache.0)
                .await
                .ok()
                .context("cannot read source session membership")?;
            if count == 0 {
                ensure!(
                    millis(time)? >= snapshot.now_ms.saturating_add(snapshot.bucket_ttl),
                    "source session bucket disappeared before expiry"
                );
                return Ok(false);
            }
            ensure!(
                count == snapshot.count && members.len() as i64 == end - start + 1,
                "source session bucket changed during snapshot"
            );
            for (session, seen) in members {
                let session = Zeroizing::new(session);
                ensure!(
                    !session.is_empty() && (0..=snapshot.now_ms / 1000).contains(&seen),
                    "invalid source session activity"
                );
                self.write_frame("anthropic-session-seen", &seen.to_be_bytes())?;
                self.write_document("anthropic-session-member", session.as_bytes())?;
            }
            start = end + 1;
        }
        Ok(true)
    }

    pub(super) async fn install_anthropic_capacity(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let audit = self
            .anthropic_capacity
            .as_ref()
            .context("missing capacity inventory")?;
        let (minutes, buckets, members) = (
            audit.minute_counters,
            audit.session_buckets,
            audit.session_members,
        );
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let source: String = sqlx::query_scalar(
            "SELECT source_id FROM legacy_account_creation_manifest WHERE singleton=1",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(source == self.source, "capacity snapshot source mismatch");
        let observations = audit.binding_observations;
        let mut bindings = 0_u64;
        for i in 0..minutes + buckets + observations {
            match serde_json::from_slice(&self.read_frame(&format!("anthropic-capacity:{i}"))?)? {
                Record::Binding {
                    account,
                    group,
                    expires_ms,
                } => {
                    let member = self.read_document("anthropic-sticky-member")?;
                    let tag = store.legacy_anthropic_session_tag(std::str::from_utf8(&member)?);
                    bindings += u64::from(
                        bindings::install(&mut tx, account, &group, &tag, expires_ms).await?,
                    );
                }
                Record::Minute {
                    account,
                    minute,
                    requests,
                } => {
                    sqlx::query("INSERT INTO legacy_anthropic_rpm(account_id,minute,requests) VALUES(?,?,?)").bind(account.to_string()).bind(minute).bind(requests).execute(&mut *tx).await?;
                }
                Record::Bucket {
                    account,
                    expires_ms,
                    count,
                } => {
                    let id = account.to_string();
                    sqlx::query("INSERT INTO legacy_anthropic_session_buckets(account_id,expires_ms) VALUES(?,?)").bind(&id).bind(expires_ms).execute(&mut *tx).await?;
                    for _ in 0..count {
                        let seen = i64::from_be_bytes(
                            self.read_frame("anthropic-session-seen")?
                                .as_slice()
                                .try_into()?,
                        );
                        let member = self.read_document("anthropic-session-member")?;
                        let tag = store.legacy_anthropic_session_tag(
                            std::str::from_utf8(&member).context("invalid staged session")?,
                        );
                        sqlx::query("INSERT INTO legacy_anthropic_sessions(account_id,session_tag,last_seen) VALUES(?,?,?)").bind(&id).bind(tag).bind(seen).execute(&mut *tx).await?;
                    }
                }
            }
        }
        let totals: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM legacy_anthropic_rpm),
                    (SELECT count(*) FROM legacy_anthropic_session_buckets),
                    (SELECT count(*) FROM legacy_anthropic_sessions),
                    (SELECT count(*) FROM legacy_anthropic_bindings)",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(
            totals
                == (
                    minutes.try_into()?,
                    buckets.try_into()?,
                    members.try_into()?,
                    bindings.try_into()?
                ),
            "candidate account capacity counts differ"
        );
        tx.commit().await?;
        self.anthropic_capacity
            .as_mut()
            .expect("verified capacity inventory")
            .group_bindings = bindings;
        Ok(())
    }
}
