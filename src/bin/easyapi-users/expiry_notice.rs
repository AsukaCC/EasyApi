use super::{archive::open_copy, stage::Stage};
use anyhow::{Context, Result, ensure};
use sqlx::Connection;
use std::path::Path;

pub(super) const ENABLED: &str = "subscription_expiry_notify_enabled";

fn setting(frame: &[u8]) -> Result<Option<bool>> {
    // collect_setting uses distinct frames for a missing key and an empty PG string.
    if frame == b"\0" {
        return Ok(None);
    }
    let raw = if frame == b"\0\0" {
        ""
    } else {
        std::str::from_utf8(frame)?
    };
    Ok(Some(!matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "false" | "0" | "off" | "disabled"
    )))
}

impl Stage {
    pub(super) async fn install_expiry_notice(&mut self, path: &Path) -> Result<()> {
        let enabled = setting(&self.read_frame(ENABLED)?)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let saved: Option<bool> = sqlx::query_scalar(
            "UPDATE panel_settings SET subscription_expiry_notify_enabled=coalesce(subscription_expiry_notify_enabled,?1)
             WHERE singleton=1 AND (subscription_expiry_notify_enabled IS NULL OR subscription_expiry_notify_enabled=coalesce(?1,1))
             RETURNING subscription_expiry_notify_enabled"
        ).bind(enabled).fetch_optional(&mut *tx).await?.context("candidate subscription expiry notification switch conflicts with source")?;
        ensure!(
            saved.unwrap_or(true) == enabled.unwrap_or(true),
            "subscription expiry notification switch readback mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_absence_and_explicit_values_follow_upstream_defaults() {
        assert_eq!(setting(b"\0").unwrap(), None);
        for raw in ["false", " 0 ", " Off", "dIsAbLeD "] {
            assert_eq!(setting(raw.as_bytes()).unwrap(), Some(false));
        }
        for raw in ["\0\0", "true", "on", "yes", "no", "unknown"] {
            assert_eq!(setting(raw.as_bytes()).unwrap(), Some(true));
        }
    }
}
