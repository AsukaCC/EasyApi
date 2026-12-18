//! Preserve the fixed gateway's per-key HTTP audio and realtime billing identities.
use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

#[derive(Default, Serialize)]
pub(super) struct Audit {
    #[serde(flatten)]
    counts: Counts,
    source_tables: Vec<String>,
}

#[derive(Default, PartialEq, Serialize, sqlx::FromRow)]
struct Counts {
    identities: i64,
    http: i64,
    realtime: i64,
    with_usage: i64,
    live: i64,
    archived: i64,
}

#[derive(Serialize, Deserialize, sqlx::FromRow)]
struct Entry {
    key_id: String,
    request_id: String,
    has_usage: bool,
    live: bool,
    archived: bool,
    live_fingerprint: Option<String>,
    archived_fingerprint: Option<String>,
}

impl Stage {
    pub(super) async fn collect_voice_charges(&mut self, pg: &mut PgConnection) -> Result<()> {
        // starts_with treats the underscore in each forced prefix literally.
        let filter = "api_key_id IS NOT NULL AND (starts_with(request_id,'grok_audio:') OR starts_with(request_id,'grok_realtime:'))";
        let mut sources = vec![format!(
            "SELECT api_key_id,request_id,0 AS source,NULL::text AS fingerprint FROM public.usage_logs WHERE {filter}"
        )];
        let mut audit = Audit::default();
        for (i, table) in [
            "public.usage_billing_dedup",
            "public.usage_billing_dedup_archive",
        ]
        .iter()
        .enumerate()
        {
            let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
                .bind(table)
                .fetch_one(&mut *pg)
                .await?;
            if exists {
                audit.source_tables.push((*table).to_owned());
                let source = i + 1;
                sources.push(format!("SELECT api_key_id,request_id,{source} AS source,request_fingerprint AS fingerprint FROM {table} WHERE {filter}"));
            }
        }
        let rows = sources.join(" UNION ALL ");
        let query = format!("SELECT api_key_id::text AS key_id, request_id,
            bool_or(source=0) AS has_usage, bool_or(source=1) AS live, bool_or(source=2) AS archived,
            max(fingerprint) FILTER(WHERE source=1) AS live_fingerprint,
            max(fingerprint) FILTER(WHERE source=2) AS archived_fingerprint
            FROM ({rows}) s GROUP BY api_key_id,request_id");
        let mut rows = sqlx::query_as::<_, Entry>(&query).fetch(&mut *pg);
        while let Some(entry) = rows
            .try_next()
            .await
            .context("cannot inventory historical voice charges")?
        {
            ensure!(
                entry
                    .live_fingerprint
                    .as_deref()
                    .zip(entry.archived_fingerprint.as_deref())
                    .is_none_or(|(a, b)| a.trim() == b.trim()),
                "conflicting historical voice billing fingerprints"
            );
            let http = entry.request_id.starts_with("grok_audio:");
            self.write_frame(
                &format!("grok-voice:{}", audit.counts.identities),
                &Zeroizing::new(serde_json::to_vec(&entry)?),
            )?;
            audit.counts.identities += 1;
            audit.counts.http += i64::from(http);
            audit.counts.realtime += i64::from(!http);
            audit.counts.with_usage += i64::from(entry.has_usage);
            audit.counts.live += i64::from(entry.live);
            audit.counts.archived += i64::from(entry.archived);
        }
        self.voice_charge_audit = Some(audit);
        Ok(())
    }

    pub(super) async fn install_voice_charges(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let count = self
            .voice_charge_audit
            .as_ref()
            .context("missing voice billing inventory")?
            .counts
            .identities;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for index in 0..count {
            let frame = self.read_frame(&format!("grok-voice:{index}"))?;
            let e: Entry = serde_json::from_slice(&frame)
                .ok()
                .context("invalid staged voice billing identity")?;
            let key = uuid::Uuid::parse_str(&e.key_id)
                .context("invalid historical voice key reference")?;
            let (mode, tag) = store.grok_voice_billing_tag(&e.request_id)?;
            let fingerprint = e
                .live_fingerprint
                .or(e.archived_fingerprint)
                .map(|s| store.grok_voice_billing_fingerprint(&s));
            // Fresh, unpublished candidate. An existing different identity must abort the transaction.
            sqlx::query("INSERT INTO legacy_grok_voice_charges(key_id,request_tag,mode,has_usage,has_live_debit,has_archived_debit,fingerprint_tag) VALUES(?,?,?,?,?,?,?)")
                .bind(key.to_string()).bind(tag).bind(mode).bind(e.has_usage).bind(e.live).bind(e.archived).bind(fingerprint)
                .execute(&mut *tx).await.context("cannot restore historical voice charge")?;
        }
        let installed: Counts = sqlx::query_as("SELECT count(*) AS identities,count(*) FILTER(WHERE mode='http') AS http,
            count(*) FILTER(WHERE mode='realtime') AS realtime,count(*) FILTER(WHERE has_usage) AS with_usage,
            count(*) FILTER(WHERE has_live_debit) AS live,count(*) FILTER(WHERE has_archived_debit) AS archived FROM legacy_grok_voice_charges")
            .fetch_one(&mut *tx).await?;
        let expected = self
            .voice_charge_audit
            .as_ref()
            .context("missing voice billing inventory")?;
        ensure!(
            expected.counts == installed,
            "historical voice billing inventory mismatch"
        );
        tx.commit().await?;
        Ok(())
    }
}
