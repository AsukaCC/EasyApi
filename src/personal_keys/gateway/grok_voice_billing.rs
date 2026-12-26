//! Billing evidence for imported and previously recorded voice calls.
use crate::Store;
#[cfg(feature = "legacy-postgres")]
use crate::personal_keys::crypto;

impl Store {
    pub fn grok_voice_billing_tag(&self, stable: &str) -> anyhow::Result<(&'static str, Vec<u8>)> {
        let mode = if stable.starts_with("grok_audio:") {
            "http"
        } else if stable.starts_with("grok_realtime:") {
            "realtime"
        } else {
            anyhow::bail!("invalid voice billing namespace");
        };
        Ok((mode, self.billing_request_tag(stable)))
    }
    #[cfg(feature = "legacy-postgres")]
    pub fn grok_voice_billing_fingerprint(&self, value: &str) -> Vec<u8> {
        crypto::digest(
            &self.1,
            b"grok-voice/legacy-fingerprint/v1",
            value.trim().as_bytes(),
        )
    }
}

use super::{Error, Result, tariff::group::amount};
use crate::wallet::Amount;
use bigdecimal::BigDecimal;
use serde::{Deserialize, Serialize};
mod measure;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    Tts,
    Stt,
    Realtime,
}
impl Mode {
    fn divisor(self) -> u32 {
        match self {
            Self::Tts => 1_000_000,
            Self::Stt => 3600,
            Self::Realtime => 60,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Quote {
    mode: Mode,
    endpoint: String,
    unit: BigDecimal,
    account_cost: Option<BigDecimal>,
    billing_mode: String,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Meter {
    pub quantity: BigDecimal,
    request_id: String,
}
impl Quote {
    pub(super) fn costs(
        &self,
        quantity: &BigDecimal,
        rate: i64,
    ) -> Result<(BigDecimal, Amount, Option<BigDecimal>)> {
        if self.unit < 0 || quantity < &BigDecimal::from(0) || rate < 0 {
            return Err(Error::storage());
        }
        let base = &self.unit * quantity / self.mode.divisor();
        let paid = amount(&base * BigDecimal::new(rate.into(), 8))?;
        Ok((base, paid, self.account_cost.clone()))
    }
}
