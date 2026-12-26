//! Historical subscription grants, expiry, reminders and offline receipt verification.
mod activate;
mod expiry;
#[cfg(feature = "legacy-postgres")]
mod legacy;
mod payment;
mod pending;
mod repo;

pub use expiry::{expire_and_activate, run_expiry_reminders};
#[cfg(feature = "legacy-postgres")]
pub use legacy::{checked_receipt, legacy_extend_namespace, reset_fingerprint};
pub(crate) use payment::fulfill_imported_payment_grant;

use crate::Store;
use chrono::{DateTime, SecondsFormat, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};
use sqlx::SqliteConnection;

enum Error {
    InvalidGrant,
    Unproven,
    Storage,
}
type Result<T> = std::result::Result<T, Error>;
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Storage
    }
}

fn stamp(us: i64) -> Result<String> {
    let time = DateTime::<Utc>::from_timestamp_micros(us).ok_or(Error::Storage)?;
    Ok(time.to_rfc3339_opts(SecondsFormat::AutoSi, true))
}
