use crate::{Store, personal_keys::crypto};
use anyhow::ensure;
use sqlx::SqliteConnection;

#[derive(Debug)]
pub(super) struct RecordedCharge;
impl std::fmt::Display for RecordedCharge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("usage billing identity already recorded")
    }
}
impl std::error::Error for RecordedCharge {}

impl Store {
    pub fn billing_request_tag(&self, stable: &str) -> Vec<u8> {
        let domain: &[u8] =
            if stable.starts_with("grok_audio:") || stable.starts_with("grok_realtime:") {
                b"grok-voice/billing/v1"
            } else if stable.starts_with("grok-video:") {
                b"grok-video/completion/v1"
            } else {
                b"usage-billing/request/v1"
            };
        crypto::digest(&self.1, domain, stable.as_bytes())
    }

    #[cfg(feature = "legacy-postgres")]
    pub fn legacy_billing_fingerprint(&self, fp: &str) -> Vec<u8> {
        crypto::digest(
            &self.1,
            b"usage-billing/legacy-fingerprint/v1",
            fp.trim().as_bytes(),
        )
    }
}

pub(super) fn generated_tag(store: &Store, id: &str, price: Option<&str>) -> Vec<u8> {
    let prefix = if price == Some("grok-web-search-v1") {
        "web_search"
    } else {
        "client"
    };
    store.billing_request_tag(&format!("{prefix}:{id}"))
}

pub(super) async fn recorded(
    db: &mut SqliteConnection,
    key: &str,
    tag: &[u8],
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM usage_billing_keys WHERE key_id=? AND request_tag=?)",
    )
    .bind(key)
    .bind(tag)
    .fetch_one(db)
    .await
}

#[derive(sqlx::FromRow)]
struct Native {
    id: String,
    key_id: String,
    request_tag: Vec<u8>,
    wallet_fingerprint: Option<Vec<u8>>,
    debit_us: Option<i64>,
    charge_fields: Option<String>,
    measured_us: i64,
    price_version: Option<String>,
    stable_media: bool,
    fingerprint_request_id: Option<String>,
}

impl Native {
    async fn insert(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        backfill: bool,
    ) -> anyhow::Result<()> {
        // Voice may expose a masked ID in usage history. The meter saved the digest
        // of the original provider ID before masking. Video likewise bills by task.
        let generated;
        let tag = if let Some(request) = &self.fingerprint_request_id {
            generated = store.billing_request_tag(request);
            &generated
        } else if self.stable_media {
            &self.request_tag
        } else {
            generated = generated_tag(store, &self.id, self.price_version.as_deref());
            &generated
        };
        let fp = match (&self.wallet_fingerprint, &self.charge_fields) {
            (Some(wallet), None) => wallet.clone(),
            (None, Some(fields)) => crypto::digest(
                &store.1,
                b"usage-billing/native-charge/v1",
                fields.as_bytes(),
            ),
            _ => anyhow::bail!("incomplete native billing fingerprint"),
        };
        let live_us = self.debit_us.unwrap_or_else(|| {
            if backfill {
                self.measured_us
            } else {
                chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
                    .timestamp_micros()
            }
        });
        let inserted=sqlx::query("INSERT INTO usage_billing_keys(key_id,request_tag,fingerprint,source,receipt_id,live_us)
            VALUES(?,?,?,'',?,?) ON CONFLICT(key_id,request_tag) DO NOTHING")
            .bind(&self.key_id).bind(tag).bind(&fp).bind(&self.id).bind(live_us)
            .execute(&mut *db).await?.rows_affected();
        if inserted == 0 {
            if !backfill {
                return Err(RecordedCharge.into());
            }
            // A concurrent service can settle a previously unindexed receipt while
            // the upgrade scan is in progress. Never merge it with another charge.
            let same: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM usage_billing_keys WHERE key_id=? AND request_tag=?
                AND source='' AND receipt_id=? AND fingerprint=?)",
            )
            .bind(&self.key_id)
            .bind(tag)
            .bind(&self.id)
            .bind(&fp)
            .fetch_one(db)
            .await?;
            ensure!(same, "usage billing request fingerprint conflict");
        }
        Ok(())
    }
}

// Use the committed debit fingerprint when present. Other charges bind their
// exact persisted amounts, routing, tariff and meter to the admitted payload.
const NATIVE_SELECT:&str="SELECT m.id,m.key_id,m.request_tag,m.measured_us,m.price_version,m.fingerprint_request_id,
    (m.voice_meter IS NOT NULL OR m.video_meter IS NOT NULL) AS stable_media,
    d.created_at_us AS debit_us, d.fingerprint AS wallet_fingerprint, CASE WHEN d.key_id IS NULL THEN json_array(
    hex(m.payload_tag),m.user_id,m.account_id,m.key_id,m.group_id,m.subscription_id,m.tariff,m.price_version,coalesce(m.bedrock_upstream_model,m.vertex_upstream_model,m.model),
    m.rate_e8,m.final_rate_e4,m.account_rate_e4,m.base_cost,m.actual_cost,m.account_stats_cost,m.meter_total,m.meter_windows,m.meter_account,
    m.input_tokens,m.output_tokens,m.cached_input,m.generated_image_tokens,m.voice_meter,m.video_meter,m.image_output,m.dynamic_rule)
    || CASE WHEN m.price_version='gemini-count-v1' THEN json_array(m.chat_platform,m.gemini_upstream,m.gemini_simple,m.gemini_image_output) ELSE '' END
    || CASE WHEN m.antigravity_image_output>0 THEN json_array(m.antigravity_image_output) ELSE '' END
    || CASE WHEN m.messages_simple=1 THEN 'messages-simple' ELSE '' END
    || CASE WHEN m.ws_simple=1 THEN 'responses-ws-simple' ELSE '' END
    || CASE WHEN m.responses_simple=1 THEN 'responses-http-simple' ELSE '' END
    || CASE WHEN m.chat_simple=1 THEN 'chat-simple' ELSE '' END
    || CASE WHEN m.embeddings_simple=1 THEN 'embeddings-simple' ELSE '' END
    || CASE WHEN m.search_quota_platform IS NOT NULL THEN json_array(m.search_quota_platform,m.alpha_search_simple) ELSE '' END
    || CASE WHEN m.media_simple=1 THEN 'media-simple' ELSE '' END
    || CASE WHEN m.voice_simple=1 THEN 'voice-simple' ELSE '' END
    || CASE WHEN m.grok_search_simple=1 THEN 'grok-search-simple' ELSE '' END
    END AS charge_fields FROM message_calls m LEFT JOIN wallet_usage_debits d ON d.key_id=m.key_id AND d.request_tag=m.request_tag";

pub(super) async fn record_settled(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> anyhow::Result<()> {
    let row: Native = sqlx::query_as(&format!(
        "{NATIVE_SELECT} WHERE m.id=? AND m.state='settled'"
    ))
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    row.insert(store, db, false).await
}

pub(super) async fn backfill(store: &Store) -> anyhow::Result<()> {
    loop {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        let after: Option<String> =
            sqlx::query_scalar("SELECT after_id FROM usage_billing_backfill WHERE singleton=1")
                .fetch_optional(&mut *tx)
                .await?;
        let Some(after) = after else { return Ok(()) };
        let rows: Vec<Native> = sqlx::query_as(&format!(
            "{NATIVE_SELECT} WHERE m.state='settled' AND m.id>? ORDER BY m.id LIMIT 256"
        ))
        .bind(after)
        .fetch_all(&mut *tx)
        .await?;
        for r in &rows {
            r.insert(store, &mut tx, true).await?;
        }
        if let Some(last) = rows.last().filter(|_| rows.len() == 256) {
            sqlx::query("UPDATE usage_billing_backfill SET after_id=? WHERE singleton=1")
                .bind(&last.id)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query("DELETE FROM usage_billing_backfill WHERE singleton=1")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            return Ok(());
        }
        tx.commit().await?;
        tokio::task::yield_now().await;
    }
}
