//! Imported installation confirmations are bound to the original request and key policy.
use crate::Store;
use anyhow::{Result, ensure};
use serde_json::{Value, json};

fn confirmation(operation: &str, raw: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let id = value["operation_id"].as_str()?;
    let suffix = id.strip_prefix("sysop-")?;
    if suffix.len() != 24 || !suffix.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let message = value["message"].as_str()?;
    match (operation, message) {
        ("update", "Already up to date") if value["already_up_to_date"] == true => Some(json!({
            "already_up_to_date":true, "message":message, "operation_id":id,
            "current_version":value["current_version"].as_str()?,
            "latest_version":value["latest_version"].as_str()?
        })),
        ("update", "Update completed. Please restart the service.")
            if value["need_restart"] == true =>
        {
            Some(json!({"message":message,"need_restart":true,"operation_id":id}))
        }
        ("rollback", "Rollback completed. Please restart the service.")
            if value["need_restart"] == true =>
        {
            Some(
                json!({"message":message,"need_restart":true,"operation_id":id,"version":value["version"].as_str()?}),
            )
        }
        _ => None,
    }
}

impl Store {
    pub fn protect_legacy_install_confirmation(
        &self,
        operation: &str,
        scope: &str,
        key: &str,
        fingerprint: &str,
        raw: &str,
    ) -> Result<Option<Vec<u8>>> {
        let Some(value) = confirmation(operation, raw) else {
            return Ok(None);
        };
        let clear = zeroize::Zeroizing::new(serde_json::to_vec(&value)?);
        let aad = format!("system-install:{scope}:{key}:{fingerprint}");
        let sealed = self
            .archive_seal(&aad, &clear)
            .map_err(|_| anyhow::anyhow!("cannot protect install confirmation"))?;
        let read = self
            .archive_open(&aad, &sealed)
            .map_err(|_| anyhow::anyhow!("cannot verify install confirmation"))?;
        ensure!(*read == *clear, "install confirmation readback mismatch");
        Ok(Some(sealed))
    }
}
