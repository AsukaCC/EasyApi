use super::{
    Error, Result, account_id, bulk_openai, crypto, dto, header_overrides, list, login_records,
    opencode, recovery, tiers,
};
use crate::accounts::FullAdmin;
use crate::{Store, proxies};
use axum::{
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use sqlx::SqliteConnection;

#[derive(Deserialize)]
struct Request {
    #[serde(rename = "type")]
    kind: String,
    credentials: Map<String, Value>,
    extra: Option<Map<String, Value>>,
}

#[derive(sqlx::FromRow)]
struct Account {
    kind: String,
    platform: String,
    parent_account_id: Option<String>,
    envelope: Vec<u8>,
}

impl Request {
    fn merge(&self, account: &Account, fields: &mut dto::PrivateFields) -> Result<()> {
        if !matches!(account.kind.as_str(), "oauth" | "setup-token") {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "NOT_OAUTH",
                "cannot apply oauth credentials to non-OAuth account",
            ));
        }
        if account.platform == "openai"
            && let Some(flag) = self
                .extra
                .as_ref()
                .and_then(|extra| extra.get(bulk_openai::LONG_CONTEXT))
        {
            bulk_openai::billing_flag(flag)?;
        }
        fields.credentials.extend(self.credentials.clone());
        dto::sanitize_credentials(&mut fields.credentials);
        login_records::normalize(&mut fields.credentials)?;
        super::model_forwarding::normalize(&account.platform, &mut fields.credentials)
            .map_err(super::model_forwarding::account_error)?;
        if account.parent_account_id.is_some() {
            if fields
                .credentials
                .keys()
                .any(|key| !super::shadow::MODEL_FIELDS.contains(&key.as_str()))
            {
                return Err(Error::ProxyFailure(
                    StatusCode::BAD_REQUEST,
                    "SPARK_SHADOW_NO_CREDENTIALS",
                    "spark shadow accounts do not hold auth credentials; only model mapping can be configured on the shadow account",
                ));
            }
            if account.kind != self.kind {
                return Err(Error::ProxyFailure(
                    StatusCode::BAD_REQUEST,
                    "SPARK_SHADOW_IMMUTABLE_TYPE",
                    "spark shadow account type cannot be changed; it must remain an OpenAI OAuth shadow",
                ));
            }
            fields.credentials.retain(|_, value| !value.is_null());
        }
        if account.platform != "openai" {
            fields.credentials.remove("model_reasoning_efforts");
        }
        header_overrides::normalize(&mut fields.credentials).map_err(|m| {
            Error::ProxyFailure(StatusCode::BAD_REQUEST, "INVALID_HEADER_OVERRIDE", m)
        })?;
        opencode::normalize(&mut fields.credentials).map_err(Error::OpenCodeRules)?;
        if account.platform == "opencode_go" {
            opencode::validate(&self.kind, &fields.credentials).map_err(opencode::invalid)?;
        }
        if let Some(mut updates) = self.extra.clone() {
            // The original extra patch is best effort. An invalid request-ID header
            // discards this patch while the authorized credential rotation succeeds.
            if updates
                .get(dto::REQUEST_ID_HEADER)
                .is_none_or(|v| dto::request_id_header(v).is_ok())
            {
                updates.remove("codex_fingerprint_seed");
                dto::clear_imported_probe_state(&mut updates);
                if !updates.is_empty() {
                    fields.extra.get_or_insert_with(Map::new).extend(updates);
                }
            }
        }
        if account.platform == "grok" {
            super::refresh::grok::clear_reauth(fields);
        }
        Ok(())
    }
}

async fn save(store: &Store, who: &FullAdmin, id: &str, input: Request) -> Result<Value> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    who.authorize_write(&mut tx).await?;
    let account = sqlx::query_as::<_, Account>(
        "SELECT a.account_type AS kind,a.platform,a.parent_account_id,d.envelope
         FROM managed_upstream_accounts a JOIN upstream_account_data d ON a.id=d.account_id
         WHERE a.id=? AND a.deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::ProxyFailure(
        StatusCode::NOT_FOUND,
        "",
        "Account not found",
    ))?;
    let mut fields = crypto::open(&store.1, id, &account.envelope)?;
    input.merge(&account, &mut fields)?;
    if input.kind != account.kind {
        if has_shadow(&mut tx, id).await? && input.kind != "oauth" {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "SPARK_SHADOW_PARENT_IMMUTABLE_TYPE",
                "cannot change account type while it has a spark shadow; delete the shadow first",
            ));
        }
        sqlx::query("UPDATE upstream_accounts SET account_type=? WHERE id=?")
            .bind(&input.kind)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let tag = if account.parent_account_id.is_some() {
        crypto::tag(
            &store.1,
            b"credentials",
            &serde_json::to_vec(&fields.credentials).map_err(|_| Error::Storage)?,
        )
    } else {
        crypto::credential_tag(
            &store.1,
            &account.platform,
            &input.kind,
            &fields.credentials,
        )?
    };
    let stamp:String = sqlx::query_scalar("UPDATE upstream_account_data SET envelope=?,credential_tag=?,opencode_usage_group=?,ollama_usage_group=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
        WHERE account_id=? RETURNING updated_at")
        .bind(crypto::seal(&store.1,id,&fields)?).bind(tag).bind(opencode::usage::group(&store.1,&account.platform,&input.kind,&fields.credentials)).bind(super::ollama::group(&store.1,&account.platform,&input.kind,&fields.credentials)).bind(id).fetch_one(&mut *tx).await?;
    let tier = tiers::resolve(&account.platform, &fields, &stamp);
    tiers::save(&mut tx, id, &tier).await?;
    recovery::change_on(&mut tx, store, id, recovery::Action::ClearError).await?;
    let result = list::detail(&mut tx, store, id).await?;
    tx.commit().await?;
    Ok(result)
}

async fn has_shadow(db: &mut SqliteConnection, id: &str) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE parent_account_id=? AND deleted_at IS NULL)")
        .bind(id).fetch_one(db).await?)
}

pub(super) async fn handle(
    State(store): State<Store>,
    who: FullAdmin,
    Path(raw): Path<String>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let id = account_id(&raw)?;
    let input: Request = serde_json::from_slice(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?;
    if !matches!(input.kind.as_str(), "oauth" | "setup-token") {
        return Err(Error::Bad("Invalid request"));
    }
    Ok(proxies::success(save(&store, &who, &id, input).await?))
}
