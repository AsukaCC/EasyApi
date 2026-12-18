//! Reconcile personal API keys without treating an upstream account or an admin API key as one.
use super::{
    related_stage::Kind,
    stage::{Stage, Stats},
};
use anyhow::{Context, Result};
use easyapi::{LegacyPersonalKey, Store};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct StagedKey {
    source_id: String,
    user_id: String,
    group_id: Option<String>,
    lookup: Option<Vec<u8>>,
    envelope: Vec<u8>,
}

impl Stage {
    pub(super) async fn apply_keys(
        &mut self,
        db: &mut SqliteConnection,
        stats: &mut Stats,
        mut projection: Option<(&Store, &mut SqliteConnection)>,
    ) -> Result<()> {
        let n = self.related_counts[Kind::Key as usize];
        let prior: i64 =
            sqlx::query_scalar("SELECT count(*) FROM legacy_personal_key_stage WHERE source_id=?")
                .bind(&self.source)
                .fetch_one(&mut *db)
                .await
                .context("cannot count staged keys")?;
        let mut seen = 0;
        for i in 0..n {
            let raw = self.read_frame(&Kind::Key.frame(i))?;
            let key = match LegacyPersonalKey::parse(&raw) {
                Ok(k) => k,
                Err(_) => {
                    #[derive(serde::Deserialize)]
                    struct Id<'a> {
                        id: &'a str,
                    }
                    let r: Id = serde_json::from_slice(&raw).context("invalid source key ID")?;
                    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_personal_key_stage WHERE source_id=? AND key_id=?)").bind(&self.source).bind(r.id).fetch_one(&mut *db).await.context("cannot reconcile invalid key")?;
                    seen += i64::from(exists);
                    stats.key_issue("unsupported_personal_key_record");
                    continue;
                }
            };
            let lookup = key.lookup(&self.key_index);
            let aad = format!("api_keys:{}", key.id);
            // IDs and credential hashes must also be free of conflicts with native keys belonging to other users.
            let live: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM personal_keys WHERE id=? OR lookup=?)",
            )
            .bind(&key.id)
            .bind(&lookup)
            .fetch_one(&mut *db)
            .await
            .context("cannot compare native keys")?;
            let staged:Option<StagedKey>=sqlx::query_as("SELECT source_id,user_id,group_id,lookup,envelope FROM legacy_personal_key_stage WHERE key_id=?").bind(&key.id).fetch_optional(&mut *db).await.context("cannot compare staged key")?;
            // The primary group can be absent from the ordered list. Check both and
            // the same-source owner before either a dry run or a real FK insert.
            let missing: bool = sqlx::query_scalar(
                "SELECT NOT EXISTS(SELECT 1 FROM legacy_user_stage WHERE source_id=?1 AND user_id=?2)
                 OR EXISTS(SELECT 1 FROM (SELECT value AS id FROM json_each(?3)
                     UNION ALL SELECT ?4 WHERE ?4 IS NOT NULL) ref
                     WHERE NOT EXISTS(SELECT 1 FROM legacy_group_stage g
                         WHERE g.source_id=?1 AND g.group_id=ref.id))",
            )
            .bind(&self.source)
            .bind(&key.owner)
            .bind(serde_json::to_string(&key.ordered_groups)?)
            .bind(&key.group)
            .fetch_one(&mut *db)
            .await?;
            if missing {
                seen += i64::from(
                    staged
                        .as_ref()
                        .is_some_and(|row| row.source_id == self.source),
                );
                stats.key_issue("unsupported_personal_key_record");
                continue;
            }
            if let Some(old) = staged {
                if old.source_id == self.source {
                    seen += 1;
                }
                if live
                    || old.source_id != self.source
                    || old.user_id != key.owner
                    || old.group_id != key.group
                    || old.lookup != lookup
                    || self.open_row(&aad, &old.envelope)?.as_slice() != raw.as_slice()
                {
                    stats.key_issue("changed_or_conflicting_personal_key");
                    continue;
                }
                if let Some((store, copy)) = projection.as_mut() {
                    key.insert(store, copy).await?;
                    stats.verified_personal_keys += 1;
                } else {
                    stats.unchanged += 1
                }
            } else if live || projection.is_some() {
                stats.key_issue("missing_or_conflicting_personal_key");
            } else if self.mode == super::Mode::CheckKeys {
                let duplicate: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM legacy_personal_key_stage WHERE lookup=?)",
                )
                .bind(&lookup)
                .fetch_one(&mut *db)
                .await
                .context("cannot verify staged key uniqueness")?;
                if duplicate {
                    stats.key_issue("conflicting_personal_key_credential")
                } else {
                    stats.inserted += 1
                }
            } else {
                let inserted=sqlx::query("INSERT INTO legacy_personal_key_stage(key_id,source_id,user_id,group_id,lookup,envelope) VALUES(?,?,?,?,?,?) ON CONFLICT DO NOTHING")
                    .bind(&key.id).bind(&self.source).bind(&key.owner).bind(&key.group).bind(lookup).bind(self.seal(&aad,&raw)?)
                    .execute(&mut *db).await.context("cannot stage key; verify same-source user and group")?.rows_affected();
                if inserted == 1 {
                    stats.inserted += 1
                } else {
                    stats.key_issue("conflicting_personal_key_credential")
                }
            }
        }
        if prior > seen {
            let missing = (prior - seen) as u64;
            stats.conflicts += missing;
            stats
                .record_issues
                .insert("unmatched_staged_personal_keys", missing);
        }
        Ok(())
    }
}
