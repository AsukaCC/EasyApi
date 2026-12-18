//! Fixed-schema offline import. No key is issued and no usage event is replayed.
use super::{crypto, dto::Policy};
use crate::Store;
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Number, Value};
use sqlx::SqliteConnection;
use zeroize::Zeroizing;

pub struct LegacyKeyIndex(Zeroizing<[u8; 32]>);
impl LegacyKeyIndex {
    pub fn from_root(root: &[u8; 32]) -> Self {
        Self(Zeroizing::new(crate::auth::keys::personal_index(
            &hkdf::Hkdf::new(None, root),
        )))
    }
}

pub struct LegacyPersonalKey {
    pub id: String,
    pub owner: String,
    pub group: Option<String>,
    pub ordered_groups: Vec<String>,
    credential: Option<Zeroizing<String>>,
    name: String,
    status: String,
    policy: Policy,
    used: [Number; 4],
    windows: [Option<i64>; 3],
    created: String,
    updated: String,
    deleted: Option<String>,
    expires: Option<String>,
    last_used: Option<String>,
}
fn time(r: &Value, k: &str) -> Result<Option<DateTime<Utc>>> {
    let v = r.get(k).context("missing legacy key timestamp")?;
    if v.is_null() {
        return Ok(None);
    }
    Ok(Some(
        DateTime::parse_from_rfc3339(v.as_str().context("invalid legacy key timestamp")?)
            .context("invalid legacy key timestamp")?
            .into(),
    ))
}
fn stamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}
fn checked_id(s: &str) -> Result<String> {
    let id = uuid::Uuid::parse_str(s).context("invalid legacy key reference")?;
    ensure!(
        !id.is_nil() && id.hyphenated().to_string() == s,
        "noncanonical legacy key reference"
    );
    Ok(s.to_owned())
}
impl LegacyPersonalKey {
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r: Value = serde_json::from_slice(raw).context("invalid legacy key record")?;
        let credential = match r.as_object_mut().and_then(|o| o.remove("key")) {
            Some(Value::String(s)) => Some(Zeroizing::new(s)),
            None => None,
            _ => anyhow::bail!("invalid credential representation"),
        };
        let text = |k: &str| r[k].as_str().context("missing legacy key text");
        let num = |k: &str| {
            r[k].as_number()
                .and_then(crate::groups::key_limit)
                .context("invalid legacy key amount")
        };
        let ips = |k: &str| {
            serde_json::from_value(r.get(k).context("missing legacy IP policy")?.clone())
                .context("invalid legacy IP policy")
        };
        let policy = Policy {
            ip_whitelist: ips("ip_whitelist")?,
            ip_blacklist: ips("ip_blacklist")?,
            quota: Some(num("quota")?),
            rate_limit_5h: Some(num("rate_limit_5h")?),
            rate_limit_1d: Some(num("rate_limit_1d")?),
            rate_limit_7d: Some(num("rate_limit_7d")?),
        };
        policy
            .validate_ips()
            .map_err(|_| anyhow::anyhow!("invalid legacy IP pattern"))?;
        let group = match r.get("group_id") {
            Some(Value::Null) => None,
            Some(Value::String(s)) => Some(checked_id(s)?),
            _ => anyhow::bail!("invalid key group"),
        };
        // The upstream JSON decoder reads null as an empty list, including null
        // string entries. An empty list falls back to the stored primary group.
        let ids = match r.get("group_ids") {
            Some(Value::Array(ids)) => ids.as_slice(),
            Some(Value::Null) => &[],
            _ => anyhow::bail!("invalid group compatibility list"),
        };
        let mut ordered_groups = Vec::with_capacity(ids.len());
        let mut seen = std::collections::HashSet::new();
        for raw in ids.iter().filter(|v| !v.is_null()) {
            let id = raw.as_str().context("invalid legacy key group")?.trim();
            if !id.is_empty() && seen.insert(id) {
                ordered_groups.push(checked_id(id)?);
            }
        }
        let deleted = time(&r, "deleted_at")?.map(stamp);
        ensure!(
            if deleted.is_none() {
                credential
                    .as_ref()
                    .is_some_and(|k| !k.is_empty() && k.chars().count() <= 128)
            } else {
                credential.is_none()
            },
            "invalid legacy key credential state"
        );
        ensure!(
            matches!(
                text("status")?,
                "active" | "inactive" | "quota_exhausted" | "expired"
            ),
            "unsupported legacy key status"
        );
        Ok(Self {
            id: checked_id(text("id")?)?,
            owner: checked_id(text("user_id")?)?,
            name: text("name")?.to_owned(),
            status: text("status")?.to_owned(),
            group,
            ordered_groups,
            credential,
            policy,
            used: [
                num("quota_used")?,
                num("usage_5h")?,
                num("usage_1d")?,
                num("usage_7d")?,
            ],
            windows: [
                time(&r, "window_5h_start")?,
                time(&r, "window_1d_start")?,
                time(&r, "window_7d_start")?,
            ]
            .map(|v| v.map(|t| t.timestamp_micros())),
            created: stamp(time(&r, "created_at")?.context("missing creation timestamp")?),
            updated: stamp(time(&r, "updated_at")?.context("missing update timestamp")?),
            deleted,
            expires: time(&r, "expires_at")?.map(stamp),
            last_used: time(&r, "last_used_at")?.map(stamp),
        })
    }
    pub fn lookup(&self, index: &LegacyKeyIndex) -> Option<Vec<u8>> {
        self.credential
            .as_ref()
            .map(|s| crypto::indexed_digest(&index.0, b"credential", s.as_bytes()))
    }
    pub async fn insert(&self, store: &Store, db: &mut SqliteConnection) -> Result<()> {
        let (lookup, sealed) = if let Some(s) = &self.credential {
            (
                Some(crypto::digest(&store.1, b"credential", s.as_bytes())),
                Some(
                    crypto::wrap(&store.1, &self.owner, &self.id, s)
                        .map_err(|_| anyhow::anyhow!("cannot seal personal key"))?,
                ),
            )
        } else {
            (None, None)
        };
        let policy = self.policy.value().to_string();
        let ordered = serde_json::to_string(&self.ordered_groups)?;
        sqlx::query("INSERT INTO personal_keys(id,user_id,group_id,name,status,lookup,envelope,policy,created_at,updated_at,deleted_at,expires_at,last_used_at,quota_used,usage_5h,usage_1d,usage_7d,window_5h_us,window_1d_us,window_7d_us,ordered_groups) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&self.id).bind(&self.owner).bind(&self.group).bind(&self.name).bind(&self.status).bind(&lookup).bind(sealed).bind(&policy)
            .bind(&self.created).bind(&self.updated).bind(&self.deleted).bind(&self.expires).bind(&self.last_used)
            .bind(self.used[0].as_str()).bind(self.used[1].as_str()).bind(self.used[2].as_str()).bind(self.used[3].as_str())
            .bind(self.windows[0]).bind(self.windows[1]).bind(self.windows[2]).bind(&ordered).execute(&mut *db).await.context("cannot project legacy personal key")?;

        // Read the final row after insert triggers. Use the candidate's own index
        // and encryption key; staging and the published database have separate keys.
        let envelope: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT envelope FROM personal_keys
             WHERE id=? AND user_id=? AND group_id IS ? AND ordered_groups=? AND name=? AND status=?
               AND policy=? AND lookup IS ? AND created_at=? AND updated_at=?
               AND deleted_at IS ? AND expires_at IS ? AND last_used_at IS ?
               AND quota_used=? AND usage_5h=? AND usage_1d=? AND usage_7d=?
               AND window_5h_us IS ? AND window_1d_us IS ? AND window_7d_us IS ?",
        )
        .bind(&self.id)
        .bind(&self.owner)
        .bind(&self.group)
        .bind(&ordered)
        .bind(&self.name)
        .bind(&self.status)
        .bind(&policy)
        .bind(&lookup)
        .bind(&self.created)
        .bind(&self.updated)
        .bind(&self.deleted)
        .bind(&self.expires)
        .bind(&self.last_used)
        .bind(self.used[0].as_str())
        .bind(self.used[1].as_str())
        .bind(self.used[2].as_str())
        .bind(self.used[3].as_str())
        .bind(self.windows[0])
        .bind(self.windows[1])
        .bind(self.windows[2])
        .fetch_optional(db)
        .await
        .context("cannot verify projected personal key")?
        .context("projected personal key fields differ from source")?;
        let opened = envelope
            .as_deref()
            .map(|bytes| {
                crypto::unwrap(&store.1, &self.owner, &self.id, bytes)
                    .map(Zeroizing::new)
                    .map_err(|_| anyhow::anyhow!("cannot verify projected personal key credential"))
            })
            .transpose()?;
        ensure!(
            opened == self.credential,
            "projected personal key credential differs from source"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn malformed_key_references_are_not_reinterpreted() {
        let a = uuid::Uuid::now_v7().to_string();
        let mut row = json!({"id":a,"user_id":a,"group_id":a,"group_ids":[a],"name":"archived","status":"inactive","quota":0,"rate_limit_5h":0,"rate_limit_1d":0,"rate_limit_7d":0,"quota_used":0,"usage_5h":0,"usage_1d":0,"usage_7d":0,"ip_blacklist":null,"ip_whitelist":[],"expires_at":null,"last_used_at":null,"window_5h_start":null,"window_1d_start":null,"window_7d_start":null,"created_at":"2025-01-01T00:00:00Z","updated_at":"2025-01-02T00:00:00Z","deleted_at":"2025-01-02T00:00:00Z"});
        let parse = |v: &Value| LegacyPersonalKey::parse(&serde_json::to_vec(v).unwrap());
        assert!(parse(&row).unwrap().credential.is_none());
        row["group_ids"] = Value::Null;
        let parsed = parse(&row).unwrap();
        assert_eq!(parsed.group.as_ref(), Some(&a));
        assert!(parsed.ordered_groups.is_empty());
        let b = uuid::Uuid::now_v7().to_string();
        row["group_ids"] = json!([null, " ", b, a, b]);
        assert_eq!(parse(&row).unwrap().ordered_groups, [b, a.clone()]);
        row["group_ids"] = json!([42]);
        assert!(parse(&row).is_err());
        row["group_ids"] = json!([a]);
        for field in ["id", "user_id", "group_id"] {
            let old = row[field].take();
            for bad in ["1", "00000000-0000-0000-0000-000000000000"] {
                row[field] = json!(bad);
                if field == "group_id" {
                    row["group_ids"] = json!([bad]);
                }
                assert!(parse(&row).is_err());
            }
            row[field] = old;
        }
        row["group_ids"] = json!([]);
        row["key"] = json!(uuid::Uuid::now_v7().to_string());
        assert!(parse(&row).is_err());
    }
}
