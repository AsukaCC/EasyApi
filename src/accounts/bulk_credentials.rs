use super::{Error, Result, crypto, header_overrides, opencode};
use crate::auth::keys::Keys;
use axum::http::StatusCode;
use serde_json::{Map, Value};
use sqlx::SqliteConnection;

const MODEL_FIELDS: [&str; 2] = ["model_mapping", "model_reasoning_efforts"];

#[derive(Default)]
pub(super) struct Changes(Map<String, Value>);

impl Changes {
    pub fn take(&mut self, input: &mut Map<String, Value>) -> Result<()> {
        if let Some(base_url) = input.remove("base_url") {
            if !base_url.is_string() {
                return Err(Error::Bad("base_url must be a string"));
            }
            self.0.insert("base_url".into(), base_url);
        }
        for key in [
            "intercept_warmup_requests",
            "custom_error_codes_enabled",
            "custom_error_codes",
        ] {
            if let Some(value) = input.remove(key) {
                if super::dto::bulk_policy_field(key, &value) != Some(true) {
                    return Err(Error::Bad("Invalid account credential field"));
                }
                self.0.insert(key.into(), value);
            }
        }
        for field in MODEL_FIELDS
            .into_iter()
            .chain([header_overrides::ENABLED, header_overrides::MAPPING])
            .chain(opencode::EDIT_FIELDS)
            .chain([
                "api_base_urls",
                super::model_forwarding::FIELD,
                "compact_model_mapping",
            ])
        {
            if let Some(value) = input.remove(field) {
                self.0.insert(field.into(), value);
            }
        }
        Ok(())
    }

    pub fn requested(&self) -> bool {
        !self.0.is_empty()
    }

    pub async fn apply(
        &mut self,
        db: &mut SqliteConnection,
        keys: &Keys,
        ids: &[String],
    ) -> Result<()> {
        let targets: Vec<(String,String,String,bool)> = sqlx::query_as(
            "SELECT id,platform,account_type,parent_account_id IS NOT NULL AND quota_dimension='spark'
             FROM managed_upstream_accounts WHERE id IN (SELECT value FROM json_each(?)) ORDER BY id"
        ).bind(serde_json::to_string(ids).map_err(|_|Error::Storage)?).fetch_all(&mut *db).await?;
        if let Some((id, ..)) = targets.iter().find(|target| target.3) {
            return Err(Error::BulkShadowCredentials(id.clone()));
        }
        let replace_models = MODEL_FIELDS.iter().any(|key| self.0.contains_key(*key));
        if self.0.contains_key(super::model_forwarding::FIELD) {
            let invalid =
                |msg| Error::ProxyFailure(StatusCode::BAD_REQUEST, "INVALID_MODEL_FORWARDING", msg);
            if targets.iter().any(|t| t.1 != "openai") {
                return Err(invalid(super::model_forwarding::PLATFORM_ERROR));
            }
            super::model_forwarding::normalize("openai", &mut self.0).map_err(invalid)?;
        }
        header_overrides::normalize(&mut self.0).map_err(|message| {
            Error::ProxyFailure(StatusCode::BAD_REQUEST, "INVALID_HEADER_OVERRIDE", message)
        })?;
        // Validate after target resolution so archived IDs still return 404 and
        // an empty legacy filter remains a no-op.
        if !targets.is_empty()
            && opencode::EDIT_FIELDS
                .iter()
                .any(|key| self.0.contains_key(*key))
        {
            return Err(Error::Bad("Unsupported bulk account update fields"));
        }
        let probe_identity_updated = [
            "base_url",
            header_overrides::ENABLED,
            header_overrides::MAPPING,
        ]
        .iter()
        .any(|key| self.0.contains_key(*key));
        for (id, platform, kind, _) in targets {
            let envelope: Vec<u8> =
                sqlx::query_scalar("SELECT envelope FROM upstream_account_data WHERE account_id=?")
                    .bind(&id)
                    .fetch_one(&mut *db)
                    .await?;
            let mut fields = crypto::open(keys, &id, &envelope)?;
            if replace_models {
                for key in MODEL_FIELDS {
                    fields.credentials.remove(key);
                }
            }
            fields.credentials.extend(self.0.clone());
            if platform == "openai" && kind == "apikey" {
                super::retired_fields::api_credentials(&mut fields.credentials);
            }
            if probe_identity_updated && let Some(extra) = fields.extra.as_mut() {
                extra.remove("upstream_billing_probe");
            }
            let tag = crypto::credential_tag(keys, &platform, &kind, &fields.credentials)?;
            sqlx::query(
                "UPDATE upstream_account_data SET envelope=?,credential_tag=? WHERE account_id=?",
            )
            .bind(crypto::seal(keys, &id, &fields)?)
            .bind(tag)
            .bind(id)
            .execute(&mut *db)
            .await?;
        }
        Ok(())
    }
}
