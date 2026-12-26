//! Shared error classification and redaction for the gateway and offline imports.
#[cfg(feature = "legacy-postgres")]
mod config;
pub(crate) mod sample;

pub(crate) const CATEGORY: &str = include_str!("aggregate/error_category.sql");
