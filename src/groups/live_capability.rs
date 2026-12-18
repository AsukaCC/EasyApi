use super::{Error, success};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
};
use axum::{extract::State, response::Response};
use serde_json::json;

pub(super) async fn read(
    State(store): State<Store>,
    credential: AdminCredential,
) -> axum::response::Result<Response> {
    credential
        .actor_on(
            &mut *store.0.acquire().await.map_err(Error::from)?,
            ScopedPermission::FullAccess,
        )
        .await?;
    Ok(success(
        json!({"supported":false,"reason":unavailable_reason().await}),
    ))
}

// Both entry points must describe the provider this process can actually use.
// Finding the host prerequisites alone does not install a provider in the service.
pub(crate) async fn unavailable_reason() -> String {
    check_environment()
        .await
        .err()
        .unwrap_or_else(|| "EasySub2api has no platform DeviceCheck provider".to_owned())
}

#[cfg(not(target_os = "macos"))]
async fn check_environment() -> Result<(), String> {
    Err("live attestation is only supported when EasySub2api runs on macOS; Windows support is not implemented yet".into())
}

#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
async fn check_environment() -> Result<(), String> {
    Err("live attestation currently requires Apple Silicon; Intel macOS is not supported".into())
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
async fn check_environment() -> Result<(), String> {
    use std::{path::PathBuf, time::Duration};
    const MISSING: &str =
        "live attestation requires the official ChatGPT app on the EasySub2api server";
    let unreadable = || format!("{MISSING}: cannot read its bundle identifier");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut paths = vec![PathBuf::from("/Applications/ChatGPT.app")];
    if let Some(home) = std::env::home_dir() {
        paths.push(home.join("Applications/ChatGPT.app"));
    }
    let mut bundle = None;
    for path in paths {
        if tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_dir()) {
            bundle = Some(path);
            break;
        }
    }
    let contents = bundle.ok_or(MISSING)?.join("Contents");
    for (relative, label) in [
        ("Resources/cua_node/bin/node", "bundled Node.js runtime"),
        (
            "Resources/native/devicecheck.node",
            "DeviceCheck native module",
        ),
    ] {
        if !tokio::fs::metadata(contents.join(relative))
            .await
            .is_ok_and(|m| !m.is_dir())
        {
            return Err(format!("{MISSING}: ChatGPT app is missing its {label}"));
        }
    }
    let output = tokio::time::timeout_at(
        deadline,
        tokio::process::Command::new("/usr/bin/plutil")
            .args(["-extract", "CFBundleIdentifier", "raw"])
            .arg(contents.join("Info.plist"))
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| unreadable())?
    .map_err(|_| unreadable())?;
    if !output.status.success() {
        return Err(unreadable());
    }
    if !String::from_utf8_lossy(&output.stdout)
        .trim()
        .starts_with("com.openai.")
    {
        return Err("the installed ChatGPT app has an unexpected bundle identifier".into());
    }
    Ok(())
}
