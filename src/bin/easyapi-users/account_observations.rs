use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use easyapi::Store;
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Clone, Copy)]
pub(super) enum Observations {
    Ollama,
    Billing,
    Protection,
    Fingerprint,
}
impl Observations {
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Protection => Store::LEGACY_PROTECTION_FIELDS,
            Self::Fingerprint => &["model_fingerprint"],
            Self::Ollama => &[
                "ollama_cloud_usage_session",
                "ollama_cloud_usage_auto_refresh",
                "ollama_cloud_usage_snapshot",
            ],
            Self::Billing => &[
                "upstream_billing_probe",
                "upstream_billing_probe_enabled",
                "upstream_billing_rate_sync_enabled",
            ],
        }
    }

    fn snapshot_column(self) -> Option<&'static str> {
        match self {
            Self::Protection => Some("protection_snapshot"),
            Self::Fingerprint => Some("fingerprint_snapshot"),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Ollama => "ollama-usage",
            Self::Billing => "billing-probe",
            Self::Protection => "account-protection",
            Self::Fingerprint => "account-fingerprint",
        }
    }

    pub(super) async fn collect(self, stage: &mut Stage, pg: &mut PgConnection) -> Result<i64> {
        let fields = self.fields();
        // Active shadow profiles already carry their complete extras in the linked-child archive.
        let independent_only = self.snapshot_column().is_some();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.accounts WHERE deleted_at IS NULL AND extra ?| $1::text[]
            AND (NOT $2 OR parent_account_id IS NULL)",
        )
        .bind(fields)
        .bind(independent_only)
        .fetch_one(&mut *pg)
        .await?;
        stage.write_frame(&format!("{}-count", self.label()), &count.to_be_bytes())?;
        let query = if independent_only {
            // Current and historical fingerprints use chunked documents. Other observations fit one frame.
            let frame_limit = match self {
                Self::Fingerprint => None,
                _ => Some(MAX_ROW as i32),
            };
            sqlx::query_scalar::<_,Option<String>>("SELECT CASE WHEN $2::integer IS NULL OR octet_length(doc)<=$2 THEN doc END FROM
                (SELECT id,json_build_object('account',id,'values',(SELECT jsonb_object_agg(key,value) FROM jsonb_each(extra)
                    WHERE key=ANY($1::text[])))::text doc FROM public.accounts WHERE deleted_at IS NULL AND parent_account_id IS NULL AND extra ?| $1::text[]) a ORDER BY id")
                .bind(fields).bind(frame_limit)
        } else {
            let credential_fields: &[&str] = if matches!(self, Self::Billing) {
                &[
                    "api_key",
                    "base_url",
                    "header_override_enabled",
                    "header_overrides",
                ]
            } else {
                &["api_key", "base_url"]
            };
            sqlx::query_scalar::<_,Option<String>>("SELECT CASE WHEN octet_length(doc)<=$3 THEN doc END FROM
            (SELECT a.id,json_build_object('account',a.id,'platform',a.platform,'kind',a.type,
              'updated',a.updated_at,'rate_multiplier',a.rate_multiplier,
              'credentials',coalesce((SELECT jsonb_object_agg(key,value) FROM jsonb_each(a.credentials)
                WHERE key=ANY($2::text[])),'{}'::jsonb),
              'proxy',CASE WHEN a.proxy_id IS NOT NULL THEN json_build_object('protocol',p.protocol,'host',p.host,
                'port',p.port,'username',p.username,'password',p.password) END,
              'values',(SELECT jsonb_object_agg(key,value) FROM jsonb_each(a.extra) WHERE key=ANY($1::text[]))
            )::text doc FROM public.accounts a LEFT JOIN public.proxies p ON p.id=a.proxy_id AND p.deleted_at IS NULL
              WHERE a.deleted_at IS NULL AND a.extra ?| $1::text[]) s ORDER BY id")
            .bind(fields).bind(credential_fields).bind(MAX_ROW as i32)
        };
        let mut rows = query.fetch(pg);
        let mut seen = 0;
        while let Some(row) = rows.try_next().await? {
            let raw = Zeroizing::new(row.context("account observation exceeds migration bound")?);
            let key = format!("{}:{seen}", self.label());
            if matches!(self, Self::Fingerprint) {
                stage.write_document(&key, raw.as_bytes())?;
            } else {
                stage.write_frame(&key, raw.as_bytes())?;
            }
            seen += 1;
        }
        ensure!(seen == count, "account observation source count mismatch");
        Ok(count)
    }

    pub(super) async fn install(self, stage: &mut Stage, path: &Path, store: &Store) -> Result<()> {
        let count = i64::from_be_bytes(
            stage
                .read_frame(&format!("{}-count", self.label()))?
                .as_slice()
                .try_into()?,
        );
        let source = Uuid::parse_str(&stage.source)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        if let Some(column) = self.snapshot_column() {
            let installed: String = sqlx::query_scalar(
                "SELECT source_id FROM legacy_account_creation_manifest WHERE singleton=1",
            )
            .fetch_one(&mut *tx)
            .await?;
            ensure!(
                installed == source.to_string(),
                "account snapshot archive source mismatch"
            );
            sqlx::query(&format!("UPDATE legacy_account_kinds SET {column}=x'' WHERE {column} IS NULL AND parent_account_id IS NULL
                AND account_id NOT IN (SELECT account_id FROM legacy_account_deletions)")).execute(&mut *tx).await?;
        }
        for i in 0..count {
            let key = format!("{}:{i}", self.label());
            let frame = if matches!(self, Self::Fingerprint) {
                stage.read_document(&key)?
            } else {
                stage.read_frame(&key)?
            };
            match self {
                Self::Protection => {
                    store
                        .archive_account_protection(&mut tx, source, &frame)
                        .await?
                }
                Self::Fingerprint => {
                    store
                        .archive_account_fingerprint(&mut tx, source, &frame)
                        .await?
                }
                Self::Ollama => store.archive_ollama_usage(&mut tx, source, &frame).await?,
                Self::Billing => store.archive_billing_probe(&mut tx, source, &frame).await?,
            }
        }
        let query = match self {
            Self::Protection => {
                "SELECT count(*) FROM legacy_account_kinds WHERE length(protection_snapshot)>0"
            }
            Self::Fingerprint => {
                "SELECT count(*) FROM legacy_account_kinds WHERE length(fingerprint_snapshot)>0"
            }
            Self::Ollama => "SELECT count(*) FROM legacy_ollama_usage",
            Self::Billing => "SELECT count(*) FROM legacy_account_billing_probes",
        };
        let total: i64 = sqlx::query_scalar(query).fetch_one(&mut *tx).await?;
        ensure!(total == count, "account observation archive count mismatch");
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
