use super::{Error, Result, Store, opening_entries, success};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;
pub(in crate::user_directory) mod edit;
mod refund;
pub(in crate::user_directory) mod wxpay;

pub(in crate::user_directory) async fn easypay_refund_failure(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    merchant: &str,
) -> Result<Option<(&'static str, String)>> {
    let row=sqlx::query_as::<_,(bool,bool,Vec<u8>)>("SELECT refund_enabled,allow_user_refund,envelope FROM managed_payment_providers WHERE id=?")
        .bind(id).fetch_optional(db).await?;
    let Some((refund, direct, envelope)) = row else {
        return Ok(None);
    };
    let input = open(store, id, refund, direct, &envelope)?.input;
    if input.provider_key != "easypay" {
        return Ok(None);
    }
    if let Some(error) = input.easypay_config_error() {
        return Ok(Some((
            "PROVIDER_UNAVAILABLE",
            format!("create provider from instance: {error}"),
        )));
    }
    let merchant = merchant.trim();
    let pid = input.field("pid").trim();
    if !merchant.is_empty() && !merchant.eq_ignore_ascii_case(pid) {
        return Ok(Some((
            "PROVIDER_METADATA_MISMATCH",
            format!("easypay pid mismatch: expected {merchant}, got {pid}"),
        )));
    }
    Ok(Some((
        "REFUND_RECOVERY_UNSUPPORTED",
        "payment provider does not support safe refund reconciliation".into(),
    )))
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(in crate::user_directory) struct Input {
    provider_key: String,
    name: String,
    config: Option<BTreeMap<String, String>>,
    supported_types: Option<Vec<String>>,
    enabled: bool,
    payment_mode: String,
    sort_order: i64,
    limits: String,
    refund_enabled: bool,
    allow_user_refund: bool,
}

fn invalid(message: &'static str) -> Error {
    Error::Protected("VALIDATION_ERROR", message)
}

impl Input {
    pub(in crate::user_directory) fn field(&self, key: &str) -> &str {
        self.config
            .as_ref()
            .and_then(|m| m.get(key))
            .map_or("", String::as_str)
    }

    pub(in crate::user_directory) fn take_stripe_order_secret(
        &mut self,
    ) -> Option<Zeroizing<String>> {
        if self.provider_key != "stripe" {
            return None;
        }
        self.config
            .as_mut()?
            .remove("secretKey")
            .filter(|s| !s.is_empty())
            .map(Zeroizing::new)
    }

    fn easypay_config_error(&self) -> Option<String> {
        for key in ["pid", "pkey", "apiBase", "notifyUrl", "returnUrl"] {
            if self.field(key).trim().is_empty() {
                return Some(format!("easypay config missing required key: {key}"));
            }
        }
        (!matches!(self.field("refundSuccessCode").trim(), "" | "0" | "1"))
            .then(|| "easypay refundSuccessCode must be 0 or 1".into())
    }

    async fn sync_active_channel(&self, db: &mut SqliteConnection, id: &str) -> Result<()> {
        use crate::payment_config::limits::{Channel, Instance};
        if !self.enabled {
            sqlx::query("DELETE FROM active_payment_channels WHERE id=?")
                .bind(id)
                .execute(db)
                .await?;
            return Ok(());
        }
        if !matches!(
            self.provider_key.as_str(),
            "stripe" | "easypay" | "alipay" | "wxpay" | "airwallex"
        ) {
            return Err(Error::OrderCreate(
                StatusCode::SERVICE_UNAVAILABLE,
                "PAYMENT_PROVIDER_ACTIVATION_UNAVAILABLE",
                "provider activation is unavailable",
            ));
        }
        let currency = self.field("currency").trim();
        let pk = if self.provider_key == "stripe" {
            if self.field("secretKey").is_empty()
                || !(currency.is_empty()
                    || currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_alphabetic()))
            {
                return Err(Error::OrderCreate(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "",
                    "internal error",
                ));
            }
            let pk = self.field("publishableKey");
            if !crate::payment_config::valid_publishable_key(pk) {
                return Err(invalid("invalid Stripe publishable key"));
            }
            pk
        } else if self.provider_key == "wxpay" {
            wxpay::validate(self)?;
            ""
        } else {
            let valid = match self.provider_key.as_str() {
                "alipay" => !self.field("appId").is_empty() && !self.field("privateKey").is_empty(),
                "airwallex" => self.airwallex_config_error().is_none(),
                _ => self.easypay_config_error().is_none(),
            };
            if !valid {
                return Err(Error::OrderCreate(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "",
                    "internal error",
                ));
            }
            ""
        };
        let mut channel = Channel::new(
            self.provider_key.clone(),
            &self
                .supported_types
                .as_deref()
                .unwrap_or_default()
                .join(","),
            &self.limits,
            currency,
            self.field("customMethods"),
        );
        channel.instance = Some(Instance {
            id: uuid::Uuid::parse_str(id).map_err(|_| Error::Data)?,
            sort_order: self.sort_order,
            payment_mode: self.payment_mode.clone(),
        });
        sqlx::query("INSERT INTO active_payment_channels(id,channel,publishable_key) VALUES(?,?,?)
            ON CONFLICT(id) DO UPDATE SET channel=excluded.channel,publishable_key=excluded.publishable_key")
            .bind(id).bind(serde_json::to_string(&channel).map_err(|_|Error::Data)?)
            .bind(pk).execute(db).await?;
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(invalid("provider name is required"));
        }
        if !matches!(
            self.provider_key.as_str(),
            "easypay" | "alipay" | "wxpay" | "stripe" | "airwallex"
        ) {
            return Err(invalid("invalid provider key"));
        }
        self.validate_methods()
    }

    fn validate_methods(&self) -> Result<()> {
        if self.provider_key != "easypay" {
            return Ok(());
        }
        #[derive(Default, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        struct Mapping {
            r#type: String,
            upstream_type: String,
        }
        let raw = self
            .config
            .as_ref()
            .and_then(|m| m.get("customMethods"))
            .map(|s| s.trim())
            .unwrap_or("");
        let mappings = if raw.is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Option<Vec<Mapping>>>(raw)
                .map_err(|_| invalid("customMethods must be a JSON array"))?
                .unwrap_or_default()
        };
        let valid =
            |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-');
        let mut names = BTreeSet::new();
        for m in &mappings {
            let key = m.r#type.trim();
            let upstream = m.upstream_type.trim();
            if key.is_empty() || upstream.is_empty() {
                return Err(invalid("customMethods upstreamType is required"));
            }
            if !key.bytes().all(valid) {
                return Err(invalid(
                    "customMethods type may only contain lowercase letters, digits, underscores, and hyphens",
                ));
            }
            if !upstream.bytes().all(|b| valid(b) || b == b'.') {
                return Err(invalid(
                    "customMethods upstreamType may only contain lowercase letters, digits, periods, underscores, and hyphens",
                ));
            }
            if key.starts_with("alipay") || key.starts_with("wxpay") {
                return Err(invalid(
                    "customMethods type cannot start with alipay or wxpay",
                ));
            }
            if !names.insert(key) {
                return Err(invalid("duplicate customMethods type"));
            }
        }
        for t in self
            .supported_types
            .iter()
            .flatten()
            .flat_map(|s| s.split(','))
            .map(str::trim)
        {
            if !matches!(t, "" | "alipay" | "wxpay") && !names.contains(t) {
                return Err(invalid(
                    "supported EasyPay custom type has no customMethods mapping",
                ));
            }
        }
        Ok(())
    }

    fn masked(mut self, id: &str) -> Value {
        if let Some(config) = &mut self.config {
            config.retain(|k, _| {
                !crate::payment_config::sensitive_provider_field(&self.provider_key, k)
            });
        }
        let joined = self.supported_types.take().unwrap_or_default().join(",");
        self.supported_types = (!joined.is_empty()).then(|| {
            joined
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect()
        });
        let mut dto = json!(self);
        dto["id"] = id.into();
        dto
    }
}

pub(in crate::user_directory) async fn easypay_checkout(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Input>> {
    let input = easypay_query_config(store, db, id).await?;
    if input.as_ref().is_some_and(|v| !v.enabled) {
        return Err(Error::PaymentConfigUnproven);
    }
    Ok(input)
}

pub(in crate::user_directory) async fn official_checkout(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    provider: &str,
) -> Result<Option<Input>> {
    let input = official_config(store, db, id, provider).await?;
    if input.as_ref().is_some_and(|v| !v.enabled) {
        return Err(Error::PaymentConfigUnproven);
    }
    Ok(input)
}

pub(in crate::user_directory) async fn alipay_query_config(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Input>> {
    official_config(store, db, id, "alipay").await
}

pub(in crate::user_directory) async fn official_config(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    provider: &str,
) -> Result<Option<Input>> {
    let row=sqlx::query_as::<_,(bool,bool,Vec<u8>)>("SELECT refund_enabled,allow_user_refund,envelope FROM managed_payment_providers WHERE id=?").bind(id).fetch_optional(db).await?;
    let Some((refund, direct, envelope)) = row else {
        return Ok(None);
    };
    let input = open(store, id, refund, direct, &envelope)?.input;
    if input.provider_key != provider {
        return Err(Error::PaymentConfigUnproven);
    }
    Ok(Some(input))
}

pub(in crate::user_directory) async fn easypay_query_config(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Input>> {
    let Some((refund,direct,envelope))=sqlx::query_as::<_,(bool,bool,Vec<u8>)>("SELECT refund_enabled,allow_user_refund,envelope FROM managed_payment_providers WHERE id=?")
        .bind(id).fetch_optional(db).await? else {return Ok(None)};
    let input = open(store, id, refund, direct, &envelope)?.input;
    if input.provider_key != "easypay" || input.easypay_config_error().is_some() {
        return Err(Error::PaymentConfigUnproven);
    }
    Ok(Some(input))
}

fn aad(id: &str, refund: bool, direct: bool) -> Vec<u8> {
    format!("EasyApi/provider/v1/{id}/{refund}/{direct}").into_bytes()
}

pub(in crate::user_directory) async fn refund_instance(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Value>> {
    let row=sqlx::query_as::<_,(bool,bool,Vec<u8>)>("SELECT refund_enabled,allow_user_refund,envelope FROM managed_payment_providers WHERE id=?")
        .bind(id).fetch_optional(&mut *db).await?;
    if let Some((refund, direct, envelope)) = row {
        return Ok(Some(
            open(store, id, refund, direct, &envelope)?.input.masked(id),
        ));
    }
    Ok(opening_entries(store, db)
        .await?
        .into_iter()
        .find(|v| v["id"] == id))
}

pub(super) async fn list(store: &Store, db: &mut SqliteConnection) -> Result<Vec<Value>> {
    let rows = sqlx::query_as::<_, (String, bool, bool, Vec<u8>)>(
        "SELECT id,refund_enabled,allow_user_refund,envelope FROM managed_payment_providers",
    )
    .fetch_all(db)
    .await?;
    let mut entries = Vec::with_capacity(rows.len());
    for (id, refund, direct, envelope) in rows {
        let stored = open(store, &id, refund, direct, &envelope)?;
        entries.push(stored.input.masked(&id));
    }
    Ok(entries)
}

#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(flatten)]
    input: Input,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created_at: Option<chrono::DateTime<chrono::Utc>>,
}

fn open(store: &Store, id: &str, refund: bool, direct: bool, envelope: &[u8]) -> Result<Stored> {
    let (nonce, cipher) = envelope
        .split_at_checked(24)
        .ok_or(Error::PaymentConfigUnproven)?;
    let bytes = Zeroizing::new(
        store
            .1
            .payment_provider
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: cipher,
                    aad: &aad(id, refund, direct),
                },
            )
            .map_err(|_| Error::PaymentConfigUnproven)?,
    );
    serde_json::from_slice(&bytes).map_err(|_| Error::PaymentConfigUnproven)
}

pub(in crate::user_directory) async fn stripe_secret(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Zeroizing<String>>> {
    stripe_config_secret(store, db, id, "secretKey").await
}

pub(in crate::user_directory) async fn stripe_order_secret(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Zeroizing<String>>> {
    let Some((refund,direct,envelope))=sqlx::query_as::<_,(bool,bool,Vec<u8>)>("SELECT refund_enabled,allow_user_refund,envelope FROM managed_payment_providers WHERE id=?")
        .bind(id).fetch_optional(db).await? else {return Ok(None)};
    let mut input = open(store, id, refund, direct, &envelope)?.input;
    Ok(input.take_stripe_order_secret())
}

pub(in crate::user_directory) async fn stripe_webhook_secret(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<Zeroizing<String>>> {
    stripe_config_secret(store, db, id, "webhookSecret").await
}

async fn stripe_config_secret(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    key: &str,
) -> Result<Option<Zeroizing<String>>> {
    let row = sqlx::query_as::<_,(bool,bool,Vec<u8>)>(
        "SELECT refund_enabled,allow_user_refund,envelope FROM managed_payment_providers WHERE id=?"
    ).bind(id).fetch_optional(db).await?;
    let Some((refund, direct, envelope)) = row else {
        return Ok(None);
    };
    let mut stored = open(store, id, refund, direct, &envelope)?;
    if !stored.input.enabled || stored.input.provider_key != "stripe" {
        return Err(Error::PaymentConfigUnproven);
    }
    let secret = stored
        .input
        .config
        .as_mut()
        .and_then(|c| c.remove(key))
        .filter(|s| !s.is_empty())
        .map(Zeroizing::new);
    Ok(secret)
}

pub(in crate::user_directory) async fn create(
    State(store): State<Store>,
    h: HeaderMap,
    body: std::result::Result<Json<Input>, JsonRejection>,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &claims).await?;
    let Json(mut input) =
        body.map_err(|_| Error::Protected("", "Invalid request: invalid provider instance"))?;
    input.validate()?;
    let originals = opening_entries(&store, &mut tx).await?;
    let id = uuid::Uuid::now_v7().to_string();
    if originals.iter().any(|row| row["id"] == id) {
        return Err(Error::Data);
    }
    input.allow_user_refund &= input.refund_enabled;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let stored = Stored {
        input,
        created_at: Some(now),
    };
    let encrypted = seal(&store, &id, &stored)?;
    sqlx::query("INSERT INTO managed_payment_providers(id,refund_enabled,allow_user_refund,envelope) VALUES(?,?,?,?)")
        .bind(&id).bind(stored.input.refund_enabled).bind(stored.input.allow_user_refund).bind(encrypted).execute(&mut *tx).await?;
    stored.input.sync_active_channel(&mut tx, &id).await?;
    tx.commit().await?;
    let mut r = receipt(stored, &id, now);
    *r.status_mut() = StatusCode::CREATED;
    Ok(r)
}

fn seal(store: &Store, id: &str, stored: &Stored) -> Result<Vec<u8>> {
    let input = &stored.input;
    let bytes = Zeroizing::new(serde_json::to_vec(stored).map_err(|_| Error::Data)?);
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).map_err(|_| Error::Data)?;
    let cipher = store
        .1
        .payment_provider
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &bytes,
                aad: &aad(id, input.refund_enabled, input.allow_user_refund),
            },
        )
        .map_err(|_| Error::Data)?;
    let mut envelope = nonce.to_vec();
    envelope.extend(cipher);
    Ok(envelope)
}

fn receipt(stored: Stored, id: &str, now: chrono::DateTime<chrono::Utc>) -> Response {
    let mut dto = stored.input.masked(id);
    dto["config"] = dto["config"].to_string().into();
    dto["supported_types"] = serde_json::Value::String(
        dto["supported_types"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(","),
    );
    if let Some(created) = stored.created_at {
        dto["created_at"] = json!(created);
    }
    dto["updated_at"] = json!(now);
    if let Some(row) = dto.as_object_mut() {
        row.retain(|_, v| v != false && v != "" && v.as_i64() != Some(0));
    }
    success(dto)
}
