//! Optional Redis snapshot accompanying the read-only PostgreSQL source.
use super::stage::Stage;
use anyhow::{Context, Result, ensure};
use redis::aio::MultiplexedConnection;
use sqlx::SqliteConnection;
use std::{env, fs::File, io::Read, time::Duration};
use zeroize::Zeroizing;

const HASHES: &str = "content_moderation:flagged_hashes";
#[derive(serde::Serialize)]
pub(super) struct CacheAudit {
    pub redis_supplied: bool,
    pub flagged_hashes: Option<i64>,
    pub bodies_expired_before_install: u64,
    pub queued_bodies_in_snapshot: u64,
    pub queued_bodies_missing_at_source: u64,
}

pub(super) struct Cache(pub(super) MultiplexedConnection);
impl Cache {
    pub async fn open() -> Result<Option<Self>> {
        let Some(path) = env::var_os("EASYAPI_LEGACY_REDIS_URL_FILE") else {
            return Ok(None);
        };
        let file = File::open(path).context("cannot open legacy Redis connection file")?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= 8192,
            "invalid Redis connection file"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                meta.permissions().mode() & 0o077 == 0,
                "legacy Redis connection file must be owner-only"
            );
        }
        let mut url = Zeroizing::new(String::new());
        file.take(8193)
            .read_to_string(&mut url)
            .ok()
            .context("invalid legacy Redis connection file")?;
        ensure!(url.len() <= 8192, "invalid legacy Redis connection file");
        let client = redis::Client::open(url.trim())
            .ok()
            .context("invalid legacy Redis connection")?;
        let secure = match &client.get_connection_info().addr {
            redis::ConnectionAddr::Unix(_) => true,
            redis::ConnectionAddr::TcpTls { insecure, .. } => !insecure,
            redis::ConnectionAddr::Tcp(host, _) => {
                host.eq_ignore_ascii_case("localhost")
                    || host
                        .trim_matches(['[', ']'])
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback())
            }
        };
        ensure!(secure, "remote Redis snapshot requires verified TLS");
        let config = redis::AsyncConnectionConfig::new()
            .set_connection_timeout(Duration::from_secs(5))
            .set_response_timeout(Duration::from_secs(10));
        let conn = client
            .get_multiplexed_async_connection_with_config(&config)
            .await
            .ok()
            .context("cannot open legacy Redis snapshot")?;
        Ok(Some(Self(conn)))
    }

    pub async fn payload(&mut self, id: &str) -> Result<Option<(i64, Zeroizing<Vec<u8>>)>> {
        let current = format!("easysub2api:prompt_audit:payload:{id}");
        let legacy = format!("sub2api:prompt_audit:payload:{id}");
        // Resolve both namespaces at one server time. GET/TTL must see the same value.
        let read: ((i64, i64), Option<Vec<u8>>, i64, Option<Vec<u8>>, i64) = redis::pipe()
            .atomic()
            .cmd("TIME")
            .cmd("GET")
            .arg(&current)
            .cmd("PTTL")
            .arg(&current)
            .cmd("GET")
            .arg(&legacy)
            .cmd("PTTL")
            .arg(&legacy)
            .query_async(&mut self.0)
            .await
            .ok()
            .context("cannot read audit payload snapshot")?;
        let ((seconds, micros), a, a_ttl, b, b_ttl) = read;
        let Some((bytes, ttl)) = a
            .map(Zeroizing::new)
            .map(|s| (s, a_ttl))
            .or(b.map(Zeroizing::new).map(|s| (s, b_ttl)))
        else {
            return Ok(None);
        };
        ensure!(ttl >= 0, "source audit payload lacks expiry");
        let expires = seconds
            .checked_mul(1000)
            .and_then(|n| n.checked_add(micros / 1000))
            .and_then(|n| n.checked_add(ttl))
            .context("invalid source audit payload expiry")?;
        Ok(Some((expires, bytes)))
    }
    pub(super) async fn scan_keys(
        &mut self,
        pattern: &str,
        cursor: u64,
    ) -> Result<(u64, Vec<String>)> {
        redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(256)
            .query_async(&mut self.0)
            .await
            .ok()
            .context("cannot enumerate historical cache keys")
    }

    pub(super) async fn expiring_string(
        &mut self,
        key: &str,
        limit: usize,
        absolute: &mut Option<bool>,
    ) -> Result<Option<(i64, Zeroizing<Vec<u8>>)>> {
        // Prefer the original millisecond timestamp. Older Redis versions
        // support only TIME + PTTL, sampled together with the bounded GET.
        let exact = match *absolute {
            Some(known) => known,
            None => {
                let probe: redis::RedisResult<i64> = redis::cmd("PEXPIRETIME")
                    .arg(key)
                    .query_async(&mut self.0)
                    .await;
                let known = match probe {
                    Ok(_) => true,
                    Err(err)
                        if err.detail().is_some_and(|s| {
                            s.to_ascii_lowercase().contains("unknown command")
                        }) =>
                    {
                        false
                    }
                    Err(_) => anyhow::bail!("cannot inspect cache expiry"),
                };
                *absolute = Some(known);
                known
            }
        };
        let (bytes, expires): (Vec<u8>, i64) = if exact {
            redis::pipe()
                .atomic()
                .cmd("GETRANGE")
                .arg(key)
                .arg(0)
                .arg(limit)
                .cmd("PEXPIRETIME")
                .arg(key)
                .query_async(&mut self.0)
                .await
                .ok()
                .context("cannot read historical cache entry")?
        } else {
            self.relative_expiry(key, limit).await?
        };
        if expires == -2 {
            return Ok(None);
        }
        ensure!(
            expires >= 0 && bytes.len() <= limit,
            "historical cache record lacks expiry or exceeds size bound"
        );
        Ok(Some((expires, Zeroizing::new(bytes))))
    }

    pub(super) async fn relative_expiry(
        &mut self,
        key: &str,
        limit: usize,
    ) -> Result<(Vec<u8>, i64)> {
        // PTTL has millisecond resolution. Bracket the observation so repeated
        // SCAN entries get the same absolute timestamp even at a clock tick.
        type Time = (i64, i64);
        let millis = |(sec, micros): Time| {
            sec.checked_mul(1000)
                .and_then(|ms| ms.checked_add(micros / 1000))
                .context("invalid Redis clock")
        };
        for _ in 0..8 {
            let (before, ttl, after, bytes): (Time, i64, Time, Vec<u8>) = redis::pipe()
                .atomic()
                .cmd("TIME")
                .cmd("PTTL")
                .arg(key)
                .cmd("TIME")
                .cmd("GETRANGE")
                .arg(key)
                .arg(0)
                .arg(limit)
                .query_async(&mut self.0)
                .await
                .ok()
                .context("cannot read historical cache entry")?;
            if ttl < 0 {
                return Ok((bytes, ttl));
            }
            let t = millis(before)?;
            if t == millis(after)? {
                return Ok((bytes, t.checked_add(ttl).context("invalid cache expiry")?));
            }
        }
        anyhow::bail!("cannot sample a consistent historical cache expiry")
    }

    async fn cardinality(&mut self) -> Result<u64> {
        redis::cmd("SCARD")
            .arg(HASHES)
            .query_async(&mut self.0)
            .await
            .ok()
            .context("cannot count historical moderation hashes")
    }
}

impl Stage {
    pub(super) async fn collect_moderation_hashes(
        &mut self,
        cache: Option<&mut Cache>,
    ) -> Result<()> {
        let Some(cache) = cache else {
            return self.write_frame(HASHES, &(-1i64).to_be_bytes());
        };
        let total = cache.cardinality().await?;
        self.write_frame(HASHES, &i64::try_from(total)?.to_be_bytes())?;
        let mut cursor = 0u64;
        let mut page = 0;
        loop {
            let (next, hashes): (u64, Vec<String>) = redis::cmd("SSCAN")
                .arg(HASHES)
                .arg(cursor)
                .arg("COUNT")
                .arg(512)
                .query_async(&mut cache.0)
                .await
                .ok()
                .context("cannot read historical moderation hashes")?;
            ensure!(
                hashes.iter().all(|s| s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))),
                "invalid historical moderation hash"
            );
            self.write_document(
                &format!("{HASHES}:{page}"),
                &serde_json::to_vec(&(next, &hashes))?,
            )?;
            if next == 0 {
                break;
            }
            page += 1;
            cursor = next;
        }
        ensure!(
            total == cache.cardinality().await?,
            "historical moderation hash count changed during snapshot"
        );
        Ok(())
    }
    pub(super) async fn install_moderation_hashes(
        &mut self,
        db: &mut SqliteConnection,
    ) -> Result<Option<i64>> {
        let total = i64::from_be_bytes(self.read_frame(HASHES)?.as_slice().try_into()?);
        if total < 0 {
            return Ok(None);
        }
        let before: i64 = sqlx::query_scalar("SELECT count(*) FROM content_moderation_hashes")
            .fetch_one(&mut *db)
            .await?;
        ensure!(before == 0, "unexpected candidate moderation hashes");
        let mut page = 0;
        loop {
            let raw = self.read_document(&format!("{HASHES}:{page}"))?;
            let (next, hashes): (u64, Vec<String>) = serde_json::from_slice(&raw)?;
            for hash in hashes {
                sqlx::query("INSERT INTO content_moderation_hashes(input_hash) VALUES(?) ON CONFLICT DO NOTHING")
                    .bind(hash).execute(&mut *db).await?;
            }
            if next == 0 {
                break;
            }
            page += 1;
        }
        let actual: i64 = sqlx::query_scalar("SELECT count(*) FROM content_moderation_hashes")
            .fetch_one(db)
            .await?;
        ensure!(actual == total, "historical moderation hashes differ");
        Ok(Some(total))
    }
}
