//! Restore an earlier candidate's source controller from its authenticated archive.
use crate::Store;
use serde::Deserialize;

#[derive(sqlx::FromRow)]
struct Mapping {
    call_hash: Vec<u8>,
    source_id: String,
    key_id: String,
    user_id: String,
    group_id: String,
    created_ms: i64,
    expires_ms: i64,
    source_account_id: String,
    envelope: Vec<u8>,
}

#[derive(Deserialize)]
struct Evidence {
    call_id_matches_hash: bool,
}

#[derive(Deserialize)]
struct Archive<'a> {
    controller: &'a str,
    call_hash: &'a str,
    key_id: &'a str,
    user_id: &'a str,
    entry_group: &'a str,
    source_account_id: &'a str,
    created_ms: i64,
    expires_ms: i64,
    source_evidence: Evidence,
}

impl Mapping {
    fn source_state(&self, store: &Store) -> Option<&'static str> {
        let hash = hex::encode(&self.call_hash);
        let aad = format!("live-billing/{}/{hash}", self.source_id);
        let bytes = store.archive_open(&aad, &self.envelope).ok()?;
        let record: Archive = serde_json::from_slice(&bytes).ok()?;
        if !record.source_evidence.call_id_matches_hash
            || record.call_hash != hash
            || record.key_id != self.key_id
            || record.user_id != self.user_id
            || record.entry_group != self.group_id
            || record.source_account_id != self.source_account_id
            || record.created_ms != self.created_ms
            || record.expires_ms != self.expires_ms
        {
            return None;
        }
        match record.controller {
            "pending" => Some("pending"),
            "observer" => Some("observer"),
            "proxy" => Some("proxy"),
            _ => None,
        }
    }
}

impl Store {
    pub(crate) async fn backfill_live_source_controllers(&self) -> Result<(), sqlx::Error> {
        let mut cursor = Vec::new();
        loop {
            let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
            let rows: Vec<Mapping> = sqlx::query_as(
                "SELECT l.call_hash,b.source_id,l.key_id,l.user_id,l.group_id,l.created_ms,
                        l.expires_ms,b.source_account_id,b.envelope
                 FROM live_call_identities l JOIN legacy_usage_manifest m ON m.singleton=1
                 JOIN legacy_live_billing_inputs b ON b.source_id=m.source_id AND b.call_hash=l.call_hash
                    AND b.key_id=l.key_id AND (l.source_account_id IS NULL OR l.source_account_id=b.source_account_id)
                 WHERE l.source_controller IS NULL AND l.closed_ms IS NULL
                    AND (l.source_mapping_until_ms IS NOT NULL OR l.ended_mapping_until_ms IS NOT NULL)
                    AND l.call_hash>? ORDER BY l.call_hash LIMIT 16",
            )
            .bind(&cursor)
            .fetch_all(&mut *tx)
            .await?;
            if rows.is_empty() {
                tx.commit().await?;
                return Ok(());
            }
            for row in rows {
                if let Some(state) = row.source_state(self) {
                    sqlx::query("UPDATE live_call_identities SET source_controller=? WHERE call_hash=? AND source_controller IS NULL")
                        .bind(state).bind(&row.call_hash).execute(&mut *tx).await?;
                }
                cursor = row.call_hash;
            }
            tx.commit().await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn reopen_restores_only_the_controller_of_the_matching_import() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("candidate.sqlite");
        let store = Store::open(&path).await?;
        sqlx::raw_sql(
            "INSERT INTO users(id,email,password_hash,role) VALUES('u','u@example.test','unused','user');
             INSERT INTO groups(id,name,platform) VALUES('g','live','openai');
             INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at)
                VALUES('k','u','old','{}','then','then','then');
             INSERT INTO legacy_usage_manifest(singleton,source_id,records,tokens,base_e10,paid_e10)
                VALUES(1,'paired',0,'0','0','0');",
        ).execute(&store.0).await?;
        for n in 0..19_u8 {
            let hash = [n; 32];
            let source = if n == 3 { "another" } else { "paired" };
            let aad_source = if n == 4 { "another" } else { source };
            let snapshot = json!({
                "call_hash":hex::encode(hash), "controller":"proxy", "key_id":"k","entry_group":"g",
                "user_id":if n == 1 {"other"} else {"u"}, "source_account_id":"a",
                "created_ms":1,"expires_ms":10,"source_evidence":{"call_id_matches_hash":n != 2}
            });
            let sealed = store
                .archive_seal(
                    &format!("live-billing/{aad_source}/{}", hex::encode(hash)),
                    &serde_json::to_vec(&snapshot)?,
                )
                .map_err(|_| anyhow::anyhow!("cannot seal fixture"))?;
            sqlx::query("INSERT INTO live_call_identities(call_hash,user_id,key_id,group_id,created_ms,expires_ms,ended_mapping_until_ms)
                VALUES(?,'u','k','g',1,10,11)").bind(hash.as_slice()).execute(&store.0).await?;
            sqlx::query("INSERT INTO legacy_live_billing_inputs VALUES(?,?,'k','a',zeroblob(32),'unknown',?)")
                .bind(source).bind(hash.as_slice()).bind(sealed).execute(&store.0).await?;
        }
        drop(store);
        for _ in 0..2 {
            let store = Store::open(&path).await?;
            let rows: Vec<Option<String>> = sqlx::query_scalar(
                "SELECT source_controller FROM live_call_identities ORDER BY call_hash",
            )
            .fetch_all(&store.0)
            .await?;
            assert_eq!(rows.len(), 19);
            for (n, row) in rows.iter().enumerate() {
                assert_eq!(row.as_deref(), (!(1..=4).contains(&n)).then_some("proxy"));
            }
            assert!(sqlx::query("UPDATE live_call_identities SET source_controller='pending' WHERE source_controller='proxy'")
                .execute(&store.0).await.is_err());
        }
        Ok(())
    }
}
