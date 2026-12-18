use super::{Error, Result, account_id, crypto, record_change};
use crate::{
    Store,
    auth::{Admin, Subject},
    proxies,
};
use axum::{
    Json,
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Input {
    account_ids: Vec<String>,
    field: String,
    #[serde(default)]
    value: Value,
}

impl Input {
    fn validate(&self) -> Result<()> {
        if self.account_ids.is_empty() {
            return Err(Error::Bad("Invalid request: account_ids is required"));
        }
        match self.field.as_str() {
            "account_uuid" | "org_uuid" if self.value.is_string() || self.value.is_null() => Ok(()),
            "account_uuid" => Err(Error::Bad("account_uuid must be string or null")),
            "org_uuid" => Err(Error::Bad("org_uuid must be string or null")),
            "intercept_warmup_requests" if self.value.is_boolean() => Ok(()),
            "intercept_warmup_requests" => {
                Err(Error::Bad("intercept_warmup_requests must be boolean"))
            }
            _ => Err(Error::Bad("Invalid request: unsupported credentials field")),
        }
    }
}

async fn write(store: &Store, who: &Subject, id: &str, field: &str, value: &Value) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    proxies::authorize_write(&mut tx, who).await?;
    let (platform,kind,shadow,envelope):(String,String,bool,Vec<u8>)=sqlx::query_as(
        "SELECT a.platform,a.account_type,a.parent_account_id IS NOT NULL AND a.quota_dimension='spark',d.envelope
         FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL")
        .bind(id).fetch_optional(&mut *tx).await?.ok_or(Error::AccountNotFound)?;
    if shadow {
        return Err(Error::Bad(
            "spark shadow accounts do not hold auth credentials; only model mapping can be configured on the shadow account",
        ));
    }
    let mut private = crypto::open(&store.1, id, &envelope)?;
    private.credentials.insert(field.to_owned(), value.clone());
    sqlx::query("UPDATE upstream_account_data SET envelope=?,credential_tag=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?")
        .bind(crypto::seal(&store.1,id,&private)?)
        .bind(crypto::credential_tag(&store.1,&platform,&kind,&private.credentials)?)
        .bind(id).execute(&mut *tx).await?;
    record_change(&mut tx, id).await?;
    tx.commit().await?;
    Ok(())
}

async fn first_missing(
    store: &Store,
    who: &Subject,
    ids: &[Option<String>],
) -> Result<Option<usize>> {
    let mut tx = store.0.begin().await?;
    proxies::authorize_write(&mut tx, who).await?;
    let missing:Option<i64>=sqlx::query_scalar(
        "SELECT j.key FROM json_each(?) j LEFT JOIN managed_upstream_accounts a ON a.id=j.value AND a.deleted_at IS NULL WHERE a.id IS NULL ORDER BY j.key LIMIT 1")
        .bind(json!(ids).to_string()).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    Ok(missing.map(|index| index as usize))
}

pub(super) async fn handle(
    State(store): State<Store>,
    Admin(who): Admin,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let input: Input = serde_json::from_slice(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?;
    input.validate()?;
    let ids: Vec<_> = input
        .account_ids
        .iter()
        .map(|raw| account_id(raw).ok())
        .collect();
    if let Some(index) = first_missing(&store, &who, &ids).await? {
        let id = ids[index].as_deref();
        let message = id.map_or_else(
            || "Account not found".into(),
            |id| format!("Account {id} not found"),
        );
        return Ok((
            StatusCode::NOT_FOUND,
            Json(json!({"code":404,"message":message})),
        )
            .into_response());
    }
    let mut success = Vec::new();
    let mut failed = Vec::new();
    let mut results = Vec::new();
    for (raw, id) in input.account_ids.iter().zip(ids) {
        let error = match write(
            &store,
            &who,
            &id.ok_or(Error::AccountNotFound)?,
            &input.field,
            &input.value,
        )
        .await
        {
            Ok(()) => None,
            Err(Error::Bad(message)) => Some(message),
            Err(Error::Storage) => Some("Account or proxy storage unavailable"),
            Err(Error::AccountNotFound) => Some("account not found"),
            Err(error) => return Err(error),
        };
        if let Some(message) = error {
            failed.push(raw);
            results.push(json!({"account_id":raw,"success":false,"error":message}));
        } else {
            success.push(raw);
            results.push(json!({"account_id":raw,"success":true}));
        }
    }
    Ok(proxies::success(
        json!({"success":success.len(),"failed":failed.len(),"success_ids":success,"failed_ids":failed,"results":results}),
    ))
}
