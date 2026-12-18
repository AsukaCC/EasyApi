use super::{Error, Input, Result, Store, Stored, open, receipt, seal};
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
pub(in crate::user_directory) struct Patch {
    name: Option<String>,
    config: Option<BTreeMap<String, String>>,
    supported_types: Option<Vec<String>>,
    enabled: Option<bool>,
    payment_mode: Option<String>,
    sort_order: Option<i64>,
    limits: Option<String>,
    refund_enabled: Option<bool>,
    allow_user_refund: Option<bool>,
}

fn protected(provider: &str, key: &str) -> bool {
    let identity: &[&str] = match provider {
        "easypay" => &["pid"],
        "alipay" => &["appid"],
        "wxpay" => &["appid", "mpappid", "mchid", "publickeyid", "certserial"],
        "stripe" => &["currency"],
        "airwallex" => &["clientid", "apibase", "accountid", "currency"],
        _ => &[],
    };
    crate::payment_config::sensitive_provider_field(provider, key)
        || identity.iter().any(|k| key.eq_ignore_ascii_case(k))
}

impl Patch {
    fn apply(self, current: &mut Input) -> Option<&'static str> {
        let mut protected_change = false;
        if let Some(patch) = self.config {
            let config = current.config.get_or_insert_with(BTreeMap::new);
            for (key, value) in patch {
                if value.is_empty()
                    && crate::payment_config::sensitive_provider_field(&current.provider_key, &key)
                {
                    continue;
                }
                if protected(&current.provider_key, &key)
                    && config.get(&key).map_or("", String::as_str) != value
                {
                    protected_change = true;
                }
                config.insert(key, value);
            }
        }
        let mut removed = false;
        if let Some(types) = self.supported_types {
            removed = current
                .supported_types
                .iter()
                .flatten()
                .flat_map(|s| s.split(','))
                .map(str::trim)
                .any(|old| !old.is_empty() && !types.iter().any(|new| new.trim() == old));
            current.supported_types = Some(types);
        }
        if let Some(v) = self.name {
            current.name = v;
        }
        if let Some(v) = self.sort_order {
            current.sort_order = v;
        }
        if let Some(v) = self.payment_mode {
            current.payment_mode = v;
        }
        if let Some(v) = self.limits {
            current.limits = v;
        }
        if let Some(v) = self.enabled {
            current.enabled = v;
        }
        if let Some(v) = self.refund_enabled {
            current.refund_enabled = v;
        }
        if let Some(v) = self.allow_user_refund {
            current.allow_user_refund = v;
        }
        current.allow_user_refund &= current.refund_enabled;
        if protected_change || self.enabled == Some(false) {
            Some("instance has pending orders")
        } else if removed {
            Some("cannot remove payment types while instance has pending orders")
        } else {
            None
        }
    }
}

pub(in crate::user_directory) async fn update(
    State(store): State<Store>,
    Path(raw): Path<String>,
    h: HeaderMap,
    body: std::result::Result<Json<Patch>, JsonRejection>,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &claims).await?;
    let id = crate::user_directory::payment_orders::order_id(&raw)?;
    let Json(patch) =
        body.map_err(|_| Error::Protected("", "Invalid request: invalid provider instance"))?;
    let row=sqlx::query_as::<_,(bool,bool,Vec<u8>)>("SELECT refund_enabled,allow_user_refund,envelope FROM managed_payment_providers WHERE id=?")
        .bind(&id).fetch_optional(&mut *tx).await?;
    let mut stored = if let Some((refund, direct, envelope)) = row {
        open(&store, &id, refund, direct, &envelope)?
    } else {
        let original = super::opening_entries(&store, &mut tx)
            .await?
            .into_iter()
            .find(|r| r["id"] == id)
            .ok_or(Error::OrderCreate(
                StatusCode::INTERNAL_SERVER_ERROR,
                "",
                "internal error",
            ))?;
        let config = patch.config.as_ref();
        let supplied = |key: &str| {
            config
                .and_then(|c| c.get(key))
                .is_some_and(|s| !s.trim().is_empty())
        };
        let recoverable = match original["provider_key"].as_str() {
            Some("airwallex") => {
                ["apiKey", "webhookSecret"].into_iter().all(supplied)
                    && ["clientId", "apiBase"].into_iter().all(|key| {
                        supplied(key)
                            || original["config"][key]
                                .as_str()
                                .is_some_and(|v| !v.trim().is_empty())
                    })
                    && (!original["config"].is_null() || supplied("currency"))
            }
            Some("stripe") => {
                supplied("secretKey") && (!original["config"].is_null() || supplied("currency"))
            }
            Some("easypay") => {
                supplied("pkey")
                    && (!original["config"].is_null()
                        || ["pid", "apiBase", "notifyUrl", "returnUrl"]
                            .into_iter()
                            .all(supplied))
            }
            Some("alipay") => {
                supplied("privateKey")
                    && (supplied("appId")
                        || original["config"]["appId"]
                            .as_str()
                            .is_some_and(|v| !v.is_empty()))
            }
            Some("wxpay") => {
                ["privateKey", "publicKey", "apiV3Key"]
                    .into_iter()
                    .all(supplied)
                    && ["appId", "mchId", "certSerial", "publicKeyId"]
                        .into_iter()
                        .all(|k| {
                            supplied(k)
                                || original["config"][k]
                                    .as_str()
                                    .is_some_and(|v| !v.is_empty())
                        })
            }
            _ => false,
        };
        if !recoverable {
            return Err(Error::PaymentConfigUnproven);
        }
        let input: Input =
            serde_json::from_value(original).map_err(|_| Error::PaymentConfigUnproven)?;
        sqlx::query("INSERT INTO removed_payment_providers(source_id,id,enabled_stripe) VALUES((SELECT source_id FROM certified_payment_config),?,?)")
            .bind(&id).bind(input.enabled && input.provider_key=="stripe").execute(&mut *tx).await?;
        Stored {
            input,
            created_at: None,
        }
    };
    if let Some(message) = patch.apply(&mut stored.input) {
        let count =
            crate::user_directory::payment_orders::pending_for_provider(&store, &mut tx, &id)
                .await?;
        if count > 0 {
            return Err(Error::PaymentChannel(
                StatusCode::CONFLICT,
                "PENDING_ORDERS",
                message,
                json!({"count":count.to_string()}),
            ));
        }
    }
    stored.input.validate_methods()?;
    let encrypted = seal(&store, &id, &stored)?;
    sqlx::query("INSERT INTO managed_payment_providers(id,refund_enabled,allow_user_refund,envelope) VALUES(?,?,?,?)
        ON CONFLICT(id) DO UPDATE SET refund_enabled=excluded.refund_enabled,allow_user_refund=excluded.allow_user_refund,envelope=excluded.envelope")
        .bind(&id).bind(stored.input.refund_enabled).bind(stored.input.allow_user_refund).bind(encrypted).execute(&mut *tx).await?;
    stored.input.sync_active_channel(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(receipt(
        stored,
        &id,
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blank_secrets_and_omitted_fields_survive_a_patch() {
        let secret = uuid::Uuid::now_v7().to_string();
        let mut row: Input = serde_json::from_value(
            json!({"provider_key":"stripe","config":{"SecretKey":secret,"currency":"USD"}}),
        )
        .unwrap();
        let patch: Patch =
            serde_json::from_value(json!({"config":{"SecretKey":"","label":"renamed"}})).unwrap();
        assert_eq!(patch.apply(&mut row), None);
        let cfg = row.config.unwrap();
        assert!(cfg["SecretKey"] == secret);
        assert_eq!(cfg["currency"], "USD");
        assert_eq!(cfg["label"], "renamed");
    }
}
