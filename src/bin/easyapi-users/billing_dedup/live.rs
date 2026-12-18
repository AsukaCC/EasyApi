//! Check the durable billing evidence for every historical Live usage row, even
//! after the Redis call mapping expires or the billing key moves to cold storage.
use anyhow::{Context, Result};
use futures_util::TryStreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, QueryBuilder, Sqlite, SqliteConnection};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub(super) struct Coverage {
    current_only: u64,
    archive_only: u64,
    current_and_archive: u64,
    no_observed_key: u64,
    invalid_call_identity: u64,
    repeated_usage_identities: i64,
    excess_usage_rows: i64,
    #[serde(skip)]
    digest: [u8; 32],
}

#[derive(Default)]
struct Audit {
    counts: Coverage,
    digest: Sha256,
}

#[derive(sqlx::FromRow)]
struct Call {
    id: String,
    key_id: Option<String>,
    request_id: Option<String>,
    session_id: Option<String>,
}

impl Audit {
    fn observe(&mut self, call: &Call, current: bool, archived: bool) {
        let valid = call.key_id.is_some()
            && call.request_id.as_deref().is_some_and(|r| {
                r.len() == 64
                    && r.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    && call.session_id.as_deref() == Some(r)
            });
        if !valid {
            self.counts.invalid_call_identity += 1;
        } else {
            match (current, archived) {
                (true, true) => self.counts.current_and_archive += 1,
                (true, false) => self.counts.current_only += 1,
                (false, true) => self.counts.archive_only += 1,
                (false, false) => self.counts.no_observed_key += 1,
            }
        }
        // A reassigned request may have exactly the same hot/archive membership.
        // Bind that association to the row without including identifiers in the report.
        for field in [
            Some(call.id.as_str()),
            call.key_id.as_deref(),
            call.request_id.as_deref(),
            call.session_id.as_deref(),
        ] {
            self.digest.update([u8::from(field.is_some())]);
            if let Some(value) = field {
                self.digest.update((value.len() as u64).to_be_bytes());
                self.digest.update(value.as_bytes());
            }
        }
        self.digest
            .update([valid as u8, current as u8, archived as u8]);
    }

    fn finish(mut self, repeats: (i64, i64)) -> Coverage {
        (
            self.counts.repeated_usage_identities,
            self.counts.excess_usage_rows,
        ) = repeats;
        self.counts.digest = self.digest.finalize().into();
        self.counts
    }
}

#[derive(sqlx::FromRow)]
struct SourceRow {
    #[sqlx(flatten)]
    call: Call,
    hot: bool,
    cold: bool,
}

pub(super) async fn source(pg: &mut PgConnection, hot: bool, cold: bool) -> Result<Coverage> {
    // Count repeats even when Redis and both dedup catalogs have expired.
    let repeats = sqlx::query_as(
        "SELECT count(*), coalesce(sum(n-1),0)::bigint FROM (
            SELECT count(*) AS n FROM public.usage_logs
            WHERE request_type=5 AND api_key_id IS NOT NULL AND session_id=request_id
              AND octet_length(request_id)=64 AND request_id COLLATE \"C\" !~ '[^0-9a-f]'
            GROUP BY api_key_id,request_id HAVING count(*)>1
        ) repeated",
    )
    .fetch_one(&mut *pg)
    .await
    .context("cannot compare repeated Live usage identities in source")?;
    let exists = |present, table: &str| {
        if present {
            format!(
                "EXISTS (SELECT 1 FROM public.{table} k WHERE k.api_key_id=u.api_key_id AND k.request_id=nullif(u.request_id,''))"
            )
        } else {
            "false".into()
        }
    };
    let hot = exists(hot, "usage_billing_dedup");
    let cold = exists(cold, "usage_billing_dedup_archive");
    // The migrated usage DTO represents a NULL request_id as an empty string.
    let sql = format!("SELECT u.id::text AS id,u.api_key_id::text AS key_id,coalesce(u.request_id,'') AS request_id,u.session_id,
        {hot} AS hot,{cold} AS cold FROM public.usage_logs u WHERE u.request_type=5 ORDER BY u.id::text COLLATE \"C\"");
    let mut rows = sqlx::query_as::<_, SourceRow>(&sql).fetch(pg);
    let mut audit = Audit::default();
    while let Some(row) = rows
        .try_next()
        .await
        .context("cannot read durable Live billing evidence")?
    {
        audit.observe(&row.call, row.hot, row.cold);
    }
    Ok(audit.finish(repeats))
}

pub(super) async fn installed(
    db: &mut SqliteConnection,
    store: &easyapi::Store,
    source_id: &str,
) -> Result<Coverage> {
    let repeats = sqlx::query_as(
        "SELECT count(*),coalesce(sum(n-1),0) FROM (
            SELECT count(*) AS n FROM legacy_usage_history
            WHERE kind='live' AND key_id IS NOT NULL AND json_type(doc,'$.request_id')='text'
              AND doc->>'session_id'=doc->>'request_id'
              AND length(doc->>'request_id')=64 AND length(CAST(doc->>'request_id' AS BLOB))=64
              AND (doc->>'request_id') NOT GLOB '*[^0-9a-f]*'
            GROUP BY key_id,doc->>'request_id' HAVING count(*)>1
        ) repeated",
    )
    .fetch_one(&mut *db)
    .await
    .context("cannot compare repeated Live usage identities in candidate")?;
    let mut audit = Audit::default();
    let mut after = String::new();
    loop {
        let calls: Vec<Call> = sqlx::query_as(
            "SELECT id,key_id,doc->>'request_id' AS request_id,doc->>'session_id' AS session_id
            FROM legacy_usage_history WHERE id>? AND kind='live' ORDER BY id LIMIT 128",
        )
        .bind(&after)
        .fetch_all(&mut *db)
        .await?;
        let Some(last) = calls.last() else {
            break;
        };
        after.clone_from(&last.id);
        let mut query = QueryBuilder::<Sqlite>::new("WITH calls(pos,key_id,tag) AS (");
        query.push_values(calls.iter().enumerate(), |mut row, (pos, call)| {
            let tag = call
                .request_id
                .as_deref()
                .filter(|r| !r.is_empty())
                .map(|r| store.billing_request_tag(r));
            row.push_bind(pos as i64)
                .push_bind(&call.key_id)
                .push_bind(tag);
        });
        query.push(") SELECT k.live_us IS NOT NULL,k.archived_us IS NOT NULL FROM calls
            LEFT JOIN usage_billing_keys k ON k.key_id=calls.key_id AND k.request_tag=calls.tag AND k.source=")
            .push_bind(source_id).push(" ORDER BY calls.pos");
        let states: Vec<(bool, bool)> = query.build_query_as().fetch_all(&mut *db).await?;
        anyhow::ensure!(
            states.len() == calls.len(),
            "incomplete Live billing key lookup"
        );
        for (call, (hot, cold)) in calls.iter().zip(states) {
            audit.observe(call, hot, cold);
        }
    }
    Ok(audit.finish(repeats))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn candidate_compares_membership_per_call_and_per_key() {
        use sqlx::Connection;
        let dir = tempfile::tempdir().unwrap();
        let (store, pool) = easyapi::Store::candidate_projection(&dir.path().join("session-key"))
            .await
            .unwrap();
        let mut db = SqliteConnection::connect(":memory:").await.unwrap();
        sqlx::query("CREATE TABLE legacy_usage_history(id TEXT PRIMARY KEY, key_id TEXT, doc TEXT, kind TEXT)").execute(&mut db).await.unwrap();
        sqlx::query("CREATE TABLE usage_billing_keys(key_id TEXT,request_tag BLOB,source TEXT,live_us INTEGER,archived_us INTEGER,PRIMARY KEY(key_id,request_tag))").execute(&mut db).await.unwrap();
        let mut expected = Audit::default();
        for (id, key, hot, cold) in [
            ("a", "first", true, false),
            ("b", "first", false, true),
            ("c", "second", false, false),
        ] {
            let hash = if id == "c" {
                "a".repeat(64)
            } else {
                id.repeat(64)
            };
            let doc = serde_json::json!({"session_id":hash,"request_id":hash});
            sqlx::query("INSERT INTO legacy_usage_history VALUES(?,?,?,'live')")
                .bind(id)
                .bind(key)
                .bind(doc.to_string())
                .execute(&mut db)
                .await
                .unwrap();
            if hot || cold {
                sqlx::query("INSERT INTO usage_billing_keys VALUES(?,?,'fixture',?,?)")
                    .bind(key)
                    .bind(store.billing_request_tag(&hash))
                    .bind(hot.then_some(1))
                    .bind(cold.then_some(1))
                    .execute(&mut db)
                    .await
                    .unwrap();
            }
            let call = Call {
                id: id.into(),
                key_id: Some(key.into()),
                request_id: Some(hash.clone()),
                session_id: Some(hash),
            };
            expected.observe(&call, hot, cold);
        }
        let expected = expected.finish((0, 0));
        assert!(installed(&mut db, &store, "fixture").await.unwrap() == expected);
        sqlx::query("UPDATE usage_billing_keys SET live_us=archived_us, archived_us=live_us")
            .execute(&mut db)
            .await
            .unwrap();
        let swapped = installed(&mut db, &store, "fixture").await.unwrap();
        assert_eq!(swapped.current_only, expected.current_only);
        assert_eq!(swapped.archive_only, expected.archive_only);
        assert_eq!(swapped.no_observed_key, 1);
        assert_ne!(swapped.digest, expected.digest);
        sqlx::query("INSERT INTO legacy_usage_history SELECT 'd',key_id,doc,kind FROM legacy_usage_history WHERE id='a'
            UNION ALL SELECT 'e',key_id,doc,kind FROM legacy_usage_history WHERE id='a'
            UNION ALL SELECT 'f',key_id,json_set(doc,'$.session_id','different'),kind FROM legacy_usage_history WHERE id='a'")
            .execute(&mut db).await.unwrap();
        let repeated = installed(&mut db, &store, "fixture").await.unwrap();
        assert_eq!(repeated.repeated_usage_identities, 1);
        assert_eq!(repeated.excess_usage_rows, 2);
        assert_eq!(repeated.invalid_call_identity, 1);
        // This call still lacks a dedup key and its replacement identity is valid.
        // Aggregate coverage alone cannot detect the reassignment.
        let replacement = "d".repeat(64);
        sqlx::query("UPDATE legacy_usage_history SET doc=json_object('request_id',?1,'session_id',?1) WHERE id='c'")
            .bind(replacement).execute(&mut db).await.unwrap();
        let reassigned = installed(&mut db, &store, "fixture").await.unwrap();
        assert_eq!(reassigned.no_observed_key, repeated.no_observed_key);
        assert_eq!(reassigned.repeated_usage_identities, 1);
        assert_ne!(reassigned.digest, repeated.digest);
        pool.close().await;
    }
}
