//! Reverse lookup of Live slots on the paired Redis copy. An upstream lease can
//! be acquired before its call is saved, or survive a closed record's expiry.
use super::{super::stage::Stage, Cache, leases::Lease};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection};

pub(super) const PREFIXES: [&str; 3] = [
    "concurrency:live:account:",
    "concurrency:live:user:",
    "concurrency:live:api_key:",
];

#[derive(Default, Serialize, sqlx::FromRow)]
pub(super) struct Inventory {
    #[sqlx(skip)]
    pub(super) staged_memberships: u64,
    #[sqlx(skip)]
    pub(super) installed_memberships: u64,
    #[sqlx(skip)]
    pub(super) expired_before_install: u64,
    #[sqlx(skip)]
    pub(super) unavailable_target: u64,
    #[sqlx(skip)]
    pub(super) released_after_source_close: u64,
    observed_memberships: i64,
    referenced_memberships: i64,
    unreferenced_fresh: i64,
    unreferenced_stale: i64,
    unreferenced_invalid_score: i64,
    distinct_leases_with_unreferenced_slots: i64,
}

#[derive(Default)]
pub(super) struct Releases {
    pub after_billing: u64,
    pub after_close: u64,
}

pub(super) async fn initialize(db: &mut SqliteConnection) -> Result<()> {
    sqlx::raw_sql("CREATE TABLE live_slots(set_digest BLOB NOT NULL, lease_digest BLOB NOT NULL,
        referenced INTEGER NOT NULL DEFAULT 0, age TEXT, PRIMARY KEY(set_digest,lease_digest)) WITHOUT ROWID;
        CREATE TABLE live_call_leases(lease_hash BLOB PRIMARY KEY, calls INTEGER NOT NULL) WITHOUT ROWID")
        .execute(db).await?;
    Ok(())
}

pub(super) async fn remember(
    db: &mut SqliteConnection,
    leases: &[Lease<'_>],
    observed_leases: &[&[u8]],
) -> Result<()> {
    let mut tx = db.begin().await?;
    // Count every sampled call, including those that cannot become control identities.
    for lease in observed_leases {
        sqlx::query(
            "INSERT INTO live_call_leases VALUES(?,1)
            ON CONFLICT(lease_hash) DO UPDATE SET calls=2",
        )
        .bind(Sha256::digest(lease).as_slice())
        .execute(&mut *tx)
        .await?;
    }
    for row in leases {
        let lease = Sha256::digest(row.lease);
        for (prefix, id) in PREFIXES.iter().zip([row.account, row.user, row.api_key]) {
            let set = Sha256::new()
                .chain_update(prefix.as_bytes())
                .chain_update(id)
                .finalize();
            sqlx::query(
                "INSERT INTO live_slots(set_digest,lease_digest,referenced) VALUES(?,?,1)
                ON CONFLICT(set_digest,lease_digest) DO NOTHING",
            )
            .bind(set.as_slice())
            .bind(lease.as_slice())
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Membership<'a> {
    dimension: &'a str,
    principal: &'a str,
    lease_hash: [u8; 32],
    until_ms: i64,
    #[serde(default)]
    unique_call: bool,
}

async fn scan_set(
    cache: &mut Cache,
    db: &mut SqliteConnection,
    key: &str,
    stage: &mut Stage,
    staged: &mut u64,
) -> Result<()> {
    let digest = Sha256::digest(key.as_bytes());
    let inserted = sqlx::query("INSERT INTO seen(digest) VALUES(?) ON CONFLICT DO NOTHING")
        .bind(digest.as_slice())
        .execute(&mut *db)
        .await?;
    if inserted.rows_affected() == 0 {
        return Ok(());
    }
    let principal = PREFIXES
        .iter()
        .zip(["account", "user", "api_key"])
        .find_map(|(prefix, dimension)| {
            let id = key.strip_prefix(prefix)?;
            let parsed = uuid::Uuid::parse_str(id).ok()?;
            (parsed.to_string() == id).then_some((dimension, id))
        });
    let mut cursor = 0_u64;
    loop {
        type Page = (u64, Vec<(Vec<u8>, Vec<u8>)>);
        let (time, ttl, (next, entries)): ((i64, i64), i64, Page) = redis::pipe()
            .atomic()
            .cmd("TIME")
            .cmd("PTTL")
            .arg(key)
            .cmd("ZSCAN")
            .arg(key)
            .arg(cursor)
            .arg("COUNT")
            .arg(256)
            .query_async(&mut cache.0)
            .await
            .ok()
            .context("cannot read historical Live slots")?;
        let now_ms = super::redis_time_ms(time)?;
        let now = time.0;
        ensure!(ttl >= -2, "invalid historical Live slot TTL");
        let mut tx = db.begin().await?;
        for (member, raw) in entries {
            let score = std::str::from_utf8(&raw)
                .ok()
                .and_then(|s| s.parse::<i64>().ok());
            let age = match score {
                Some(s)
                    if (0..=now).contains(&s)
                        && (s <= now.saturating_sub(60) || matches!(ttl, -2 | 0)) =>
                {
                    "stale"
                }
                Some(s) if (0..=now).contains(&s) => "fresh",
                _ => "invalid",
            };
            // SCAN/ZSCAN may repeat entries. Keep the first observation of each membership.
            let lease_hash: [u8; 32] = Sha256::digest(&member).into();
            let write = sqlx::query("INSERT INTO live_slots(set_digest,lease_digest,age) VALUES(?,?,?)
                ON CONFLICT(set_digest,lease_digest) DO UPDATE SET age=excluded.age WHERE live_slots.age IS NULL")
                .bind(digest.as_slice()).bind(lease_hash.as_slice())
                .bind(age).execute(&mut *tx).await?;
            if write.rows_affected() == 1
                && age == "fresh"
                && !member.is_empty()
                && let (Some((dimension, principal)), Some(score)) = (principal, score)
            {
                let heartbeat_end = score
                    .checked_add(60)
                    .and_then(|s| s.checked_mul(1000))
                    .context("invalid Live heartbeat deadline")?;
                let until_ms = if ttl == -1 {
                    heartbeat_end
                } else {
                    heartbeat_end.min(
                        now_ms
                            .checked_add(ttl)
                            .context("invalid Live slot expiry")?,
                    )
                };
                if until_ms > now_ms {
                    let unique_call = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM live_call_leases
                        WHERE lease_hash=? AND calls=1)",
                    )
                    .bind(lease_hash.as_slice())
                    .fetch_one(&mut *tx)
                    .await?;
                    let membership = Membership {
                        unique_call,
                        dimension,
                        principal,
                        lease_hash,
                        until_ms,
                    };
                    stage.write_frame(
                        &format!("live-slot:{}", *staged),
                        &serde_json::to_vec(&membership)?,
                    )?;
                    *staged += 1;
                }
            }
        }
        tx.commit().await?;
        if next == 0 {
            break;
        }
        cursor = next;
    }
    Ok(())
}

pub(super) async fn inventory(
    cache: &mut Cache,
    db: &mut SqliteConnection,
    stage: &mut Stage,
) -> Result<Inventory> {
    let mut staged = 0;
    let mut cursor = 0;
    loop {
        let (next, keys) = cache.scan_keys("concurrency:live:*", cursor).await?;
        for key in keys {
            if PREFIXES.iter().any(|prefix| key.starts_with(prefix)) {
                scan_set(cache, db, &key, stage, &mut staged).await?;
            }
        }
        if next == 0 {
            break;
        }
        cursor = next;
    }
    let mut inventory: Inventory = sqlx::query_as("SELECT count(*) AS observed_memberships,
        count(*) FILTER(WHERE referenced=1) AS referenced_memberships,
        count(*) FILTER(WHERE referenced=0 AND age='fresh') AS unreferenced_fresh,
        count(*) FILTER(WHERE referenced=0 AND age='stale') AS unreferenced_stale,
        count(*) FILTER(WHERE referenced=0 AND age='invalid') AS unreferenced_invalid_score,
        count(DISTINCT lease_digest) FILTER(WHERE referenced=0) AS distinct_leases_with_unreferenced_slots
        FROM live_slots WHERE age IS NOT NULL").fetch_one(db).await?;
    inventory.staged_memberships = staged;
    Ok(inventory)
}

impl Stage {
    pub(super) async fn install_slot_inventory(
        &mut self,
        db: &mut SqliteConnection,
        staged: u64,
    ) -> Result<(u64, u64, u64, Releases)> {
        sqlx::query("INSERT INTO live_slot_inventory_source(singleton,source_id) VALUES(1,?)")
            .bind(&self.source)
            .execute(&mut *db)
            .await?;
        let mut installed = 0;
        let mut released = Releases::default();
        let mut expired = 0;
        let mut missing = 0;
        for index in 0..staged {
            let frame = self.read_frame(&format!("live-slot:{index}"))?;
            let row: Membership<'_> = serde_json::from_slice(&frame)?;
            let (now_ms, bound): (i64,bool) = sqlx::query_as(
                "SELECT CAST(round(unixepoch('subsec')*1000) AS INTEGER),CASE ?1
                    WHEN 'user' THEN EXISTS(SELECT 1 FROM users WHERE id=?2 AND deleted_at IS NULL)
                    WHEN 'api_key' THEN EXISTS(SELECT 1 FROM personal_keys k JOIN users u ON u.id=k.user_id
                        WHERE k.id=?2 AND k.deleted_at IS NULL AND u.deleted_at IS NULL)
                    WHEN 'account' THEN 1 ELSE 0 END"
            ).bind(row.dimension).bind(row.principal).fetch_one(&mut *db).await?;
            if row.until_ms <= now_ms {
                expired += 1;
            } else if !bound {
                missing += 1;
            } else {
                sqlx::query("INSERT INTO live_imported_slots(dimension,principal_id,lease_hash,until_ms) VALUES(?,?,?,?)")
                    .bind(row.dimension).bind(row.principal).bind(row.lease_hash.as_slice()).bind(row.until_ms)
                    .execute(&mut *db).await?;
                let matches: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM live_imported_slots WHERE dimension=? AND principal_id=? AND lease_hash=? AND until_ms=?)",
                )
                .bind(row.dimension).bind(row.principal).bind(row.lease_hash.as_slice()).bind(row.until_ms)
                .fetch_one(&mut *db).await?;
                ensure!(matches, "Live slot or deadline readback differs");
                installed += 1;
                if row.unique_call {
                    let origin: Option<bool> = sqlx::query_scalar(
                        "SELECT source_closed FROM live_released_memberships WHERE dimension=? AND principal_id=? AND lease_hash=?"
                    ).bind(row.dimension).bind(row.principal).bind(row.lease_hash.as_slice()).fetch_optional(&mut *db).await?;
                    if let Some(source_closed) = origin {
                        let removed = sqlx::query("DELETE FROM live_imported_slots WHERE dimension=? AND principal_id=? AND lease_hash=?")
                            .bind(row.dimension).bind(row.principal).bind(row.lease_hash.as_slice()).execute(&mut *db).await?.rows_affected();
                        ensure!(removed == 1, "Live lease release count differs");
                        if source_closed {
                            released.after_close += 1;
                        } else {
                            released.after_billing += 1;
                        }
                    }
                }
            }
        }
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM live_imported_slots")
            .fetch_one(db)
            .await?;
        ensure!(
            installed == u64::try_from(total)? + released.after_billing + released.after_close
                && installed + expired + missing == staged,
            "Live slot projection count differs"
        );
        Ok((installed, expired, missing, released))
    }
}
