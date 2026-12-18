use super::{Error, Result};
use axum::{
    extract::ConnectInfo,
    http::{header, request::Parts},
};
use chrono::{DateTime, TimeDelta, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::net::SocketAddr;
use uuid::Uuid;

fn record_source(doc: &mut Value, request: &Parts) {
    if let Some(peer) = request.extensions.get::<ConnectInfo<SocketAddr>>() {
        let ip = peer.0.ip();
        let client = request
            .extensions
            .get::<crate::TrustedProxies>()
            .map_or_else(
                || ip.to_canonical(),
                |proxies| proxies.client_ip(ip, &request.headers),
            );
        doc["client_ip"] = client.to_string().into();
    }
    let host = request
        .uri
        .authority()
        .map(|a| a.as_str())
        .or_else(|| request.headers.get(header::HOST)?.to_str().ok());
    let referer = request
        .headers
        .get(header::REFERER)
        .and_then(|v| v.to_str().ok());
    for (name, value) in [("src_host", host), ("src_url", referer)] {
        if let Some(s) = value.filter(|s| !s.is_empty()) {
            doc[name] = s.into();
        }
    }
}

async fn trade_number(db: &mut SqliteConnection, date: &str) -> Result<String> {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    for _ in 0..5 {
        let mut candidate = format!("sub2_{date}");
        while candidate.len() < 21 {
            let mut bytes = [0; 8];
            getrandom::fill(&mut bytes).map_err(|_| Error::Data)?;
            for b in bytes.into_iter().filter(|b| *b < 248) {
                candidate.push(ALPHABET[usize::from(b) % ALPHABET.len()] as char);
                if candidate.len() == 21 {
                    break;
                }
            }
        }
        let used:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payment_history_records WHERE kind='order' AND trade_no=?)")
            .bind(&candidate).fetch_one(&mut *db).await?;
        if !used {
            return Ok(candidate);
        }
    }
    Err(Error::OrderUnavailable)
}

pub(super) struct Opening {
    pub id: String,
    pub trade: String,
    pub code: String,
    pub created: DateTime<Utc>,
    pub doc: Value,
}

impl Opening {
    pub(super) fn gateway_return_url(&self, fallback: &str, token: Option<&str>) -> Result<String> {
        let mut return_url = fallback.to_owned();
        if let Some(raw) = self.doc["__archive_v1"]["canonical_return_url"].as_str() {
            let mut url = reqwest::Url::parse(raw).map_err(|_| Error::Data)?;
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("order_id", &self.id)
                .append_pair("out_trade_no", &self.trade);
            if let Some(token) = token {
                pairs.append_pair("resume_token", token);
            }
            pairs.append_pair("status", "success");
            drop(pairs);
            return_url = url.to_string();
        }
        Ok(return_url)
    }
    pub(super) async fn finish_gateway(
        mut self,
        store: &super::Store,
        mode: &str,
        source: &str,
        token: Option<String>,
        details: Result<(String, String, String)>,
    ) -> Result<Value> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        self.doc = super::admin_order(store, &mut tx, &self.id).await?;
        let previous = self.doc["status"].as_str().ok_or(Error::Data)?.to_owned();
        let (trade, url, qr) = match details {
            Ok(values) => values,
            Err(error) => {
                if previous == "PENDING" {
                    self.doc["status"] = "FAILED".into();
                    store
                        .save_fulfillment_record(&mut tx, &self.doc, &previous)
                        .await?;
                    tx.commit().await?;
                }
                return Err(error);
            }
        };
        let mut receipt = json!({});
        for (key, value) in [("pay_url", url), ("qr_code", qr)] {
            if !value.is_empty() {
                self.doc[key] = json!(value);
                receipt[key] = value.into();
            }
        }
        if !trade.is_empty() {
            if self.doc["payment_trade_no"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s != trade)
            {
                return Err(Error::Data);
            }
            self.doc["payment_trade_no"] = trade.into();
        }
        store
            .save_fulfillment_record(&mut tx, &self.doc, &previous)
            .await?;
        let receipt = self
            .created_receipt(store, &mut tx, mode, source, receipt, token)
            .await?;
        tx.commit().await?;
        Ok(receipt)
    }
    pub(super) async fn save(&self, store: &super::Store, db: &mut SqliteConnection) -> Result<()> {
        store
            .store_payment_record(
                db,
                "order",
                &self.doc,
                self.created.timestamp_micros(),
                None,
            )
            .await
            .map_err(|_| Error::OrderUnavailable)
    }

    pub(super) fn set_recharge(
        &mut self,
        method: &str,
        channel: &crate::payment_config::limits::Channel,
        price: &super::pricing::RechargePrice,
        cfg: &Value,
    ) -> Result<()> {
        let instance = channel
            .instance
            .as_ref()
            .ok_or(Error::PaymentConfigUnproven)?;
        let Value::Object(fields) = serde_json::to_value(price).map_err(|_| Error::Data)? else {
            return Err(Error::Data);
        };
        self.doc.as_object_mut().ok_or(Error::Data)?.extend(fields);
        self.doc["amount"] = self.doc["credited_points"].clone();
        self.doc["gateway_base_amount"] = self.doc["principal_amount"].clone();
        self.doc["fee_rate"] = cfg["recharge_fee_rate"].clone();
        self.doc["status"] = "PENDING".into();
        self.doc["order_type"] = "balance".into();
        self.doc["payment_type"] = method.into();
        self.doc["currency"] = channel.currency.as_str().into();
        self.doc["provider_key"] = channel.provider.as_str().into();
        self.doc["provider_instance_id"] = json!(instance.id);
        self.doc["wallet_only"] = false.into();
        for key in [
            "wallet_amount",
            "wallet_bonus_amount",
            "wallet_recharge_amount",
        ] {
            self.doc[key] = 0.into();
        }
        let mut snapshot = json!({"schema_version":2,"provider_instance_id":instance.id,"provider_key":channel.provider});
        if !instance.payment_mode.is_empty() {
            snapshot["payment_mode"] = instance.payment_mode.as_str().into();
        }
        self.doc["__archive_v1"]["provider_snapshot"] = snapshot;
        Ok(())
    }
    pub async fn new(
        db: &mut SqliteConnection,
        owner: &str,
        cfg: &Value,
        zone: Tz,
        request: &Parts,
    ) -> Result<Self> {
        let (email, name, notes): (String, String, Option<String>) = sqlx::query_as(
        "SELECT u.email,u.username,p.notes FROM users u LEFT JOIN user_directory_profiles p ON p.user_id=u.id WHERE u.id=? AND u.status='active' AND u.deleted_at IS NULL",
    )
    .bind(owner)
    .fetch_one(&mut *db)
    .await?;
        let now = DateTime::<Utc>::from(std::time::SystemTime::now());
        let timeout = cfg["order_timeout_minutes"]
            .as_i64()
            .filter(|n| *n > 0)
            .unwrap_or(30);
        let expires = now
            .checked_add_signed(TimeDelta::try_minutes(timeout).ok_or(Error::Data)?)
            .ok_or(Error::Data)?;
        let order = Uuid::now_v7().to_string();
        let trade =
            trade_number(db, &now.with_timezone(&zone).format("%Y%m%d").to_string()).await?;
        let code = format!("PAY-{order}-{}", now.timestamp_subsec_nanos() % 100000);
        let mut doc = json!({"id":order,"user_id":owner,"user_email":email,"recharge_code":code,"out_trade_no":trade,
    "created_at":now,"updated_at":now,"expires_at":expires,"affiliate_rebate_points":0,"refund_amount":0,
    "refunded_principal_amount":0,"refunded_fee_amount":0,"refunded_gateway_amount":0,"reversed_base_points":0,"reversed_bonus_points":0,"reversed_affiliate_points":0});
        record_source(&mut doc, request);
        if !name.is_empty() {
            doc["user_name"] = name.into();
        }
        if let Some(notes) = notes.filter(|v| !v.is_empty()) {
            doc["user_notes"] = notes.into();
        }
        Ok(Self {
            id: order,
            trade,
            code,
            created: now,
            doc,
        })
    }
}
