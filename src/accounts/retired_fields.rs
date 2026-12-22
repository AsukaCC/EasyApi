use super::{crypto, dto::Object};
use crate::auth::keys::Keys;
use sqlx::SqlitePool;

pub(super) fn discard(extra: &mut Object) -> bool {
    let original_len = extra.len();
    for key in [
        "anti_degrade",
        "anti_degradation",
        "protection_scope",
        "protection_mode",
        "protection_policy_version",
        "request_integrity_mode",
    ] {
        extra.remove(key);
    }
    extra.len() != original_len
}

pub(super) fn api_credentials(fields: &mut Object) {
    for key in [
        "pool_mode",
        "pool_mode_retry_count",
        "pool_mode_retry_status_codes",
        "custom_error_codes_enabled",
        "custom_error_codes",
        super::header_overrides::ENABLED,
        super::header_overrides::MAPPING,
        "temp_unschedulable_enabled",
        "temp_unschedulable_rules",
        super::dto::OPENAI_CAPABILITIES,
        "compact_model_mapping",
    ] {
        fields.remove(key);
    }
}

pub(super) fn api_extra(extra: &mut Object) {
    let bridge = [
        "codex_image_generation_bridge",
        "codex_image_generation_bridge_enabled",
        "codex_image_generation_explicit_tool_policy",
    ];
    for key in [
        "openai_passthrough",
        "openai_oauth_passthrough",
        "openai_apikey_responses_websockets_v2_mode",
        "openai_apikey_responses_websockets_v2_enabled",
        "responses_websockets_v2_enabled",
        "openai_ws_enabled",
        "openai_responses_supported",
        super::bulk_openai::MODE,
        super::openai_image_sizes::KEY,
        "images_url_to_b64_json",
        "upstream_billing_probe_enabled",
        "upstream_billing_rate_sync_enabled",
        super::bulk_openai::LONG_CONTEXT,
        super::bulk_openai::IGNORE_DEFAULT_TIER,
        super::openai_ws::COMPACT_MODE,
        "auto_pause_5h_disabled",
        "auto_pause_7d_disabled",
        "auto_pause_7d_threshold",
    ].into_iter().chain(bridge) {
        extra.remove(key);
    }
    if let Some(nested) = extra.get_mut("openai").and_then(serde_json::Value::as_object_mut) {
        for key in bridge {
            nested.remove(key);
        }
        if nested.is_empty() {
            extra.remove("openai");
        }
    }
}

pub(crate) async fn purge_retired_fields(pool: &SqlitePool, keys: &Keys) -> anyhow::Result<()> {
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let rows: Vec<(String, Vec<u8>, String, String)> = sqlx::query_as(
            "SELECT c.account_id, d.envelope, a.platform, a.account_type FROM account_extra_cleanup c
             JOIN upstream_account_data d ON d.account_id = c.account_id
             JOIN upstream_accounts a ON a.id = c.account_id LIMIT 32",
        )
        .fetch_all(&mut *tx)
        .await?;
        if rows.is_empty() {
            tx.commit().await?;
            return Ok(());
        }
        for (id, envelope, platform, kind) in rows {
            let mut fields: Object = crypto::open_json(keys, &id, &envelope)
                .map_err(|_| anyhow::anyhow!("cannot read account during extra cleanup"))?;
            let api_key = platform == "openai" && kind == "apikey";
            let mut changed = false;
            let mut tag = None;
            if let Some(extra) = fields.get_mut("extra").and_then(serde_json::Value::as_object_mut) {
                changed = discard(extra);
                if api_key {
                    let count = extra.len();
                    let nested = extra.get("openai").cloned();
                    api_extra(extra);
                    changed |= count != extra.len() || nested.as_ref() != extra.get("openai");
                }
            }
            if api_key
                && let Some(credentials) = fields.get_mut("credentials").and_then(serde_json::Value::as_object_mut)
            {
                let count = credentials.len();
                api_credentials(credentials);
                if count != credentials.len() {
                    tag = Some(crypto::credential_tag(keys, &platform, &kind, credentials)
                        .map_err(|_| anyhow::anyhow!("cannot reindex account during cleanup"))?);
                    changed = true;
                }
            }
            if changed {
                let bytes = zeroize::Zeroizing::new(serde_json::to_vec(&fields)?);
                let sealed = crypto::seal_bytes(keys, &id, &bytes)
                    .map_err(|_| anyhow::anyhow!("cannot save account during extra cleanup"))?;
                sqlx::query("UPDATE upstream_account_data SET envelope=?, credential_tag=coalesce(?,credential_tag) WHERE account_id=?")
                    .bind(sealed)
                    .bind(tag)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
            }
            sqlx::query("DELETE FROM account_extra_cleanup WHERE account_id=?")
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
    }
}
