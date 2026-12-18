use super::stage::Stage;
use anyhow::{Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

// Match upstream's provider tuple exactly; separators in provider values are data.
pub(super) fn identity_tag(stage: &Stage, raw: &[u8], channel: bool) -> Result<Vec<u8>> {
    let v: Value = serde_json::from_slice(raw).context("invalid identity document")?;
    let fields: &[&str] = if channel {
        &[
            "provider_type",
            "provider_key",
            "channel",
            "channel_app_id",
            "channel_subject",
        ]
    } else {
        &["provider_type", "provider_key", "provider_subject"]
    };
    let tuple: Vec<&str> = fields
        .iter()
        .map(|k| {
            v[k].as_str()
                .filter(|s| !s.trim().is_empty())
                .context("empty identity key field")
        })
        .collect::<Result<_>>()?;
    let encoded = Zeroizing::new(serde_json::to_vec(&tuple)?);
    Ok(stage.tag(
        if channel {
            b"channel-tuple\0"
        } else {
            b"identity-tuple\0"
        },
        &encoded,
    ))
}

// The WeChat login callback reads the current and legacy namespaces together.
// Count ambiguous subject groups; do not log or select a winner by email or recency.
pub(super) async fn inspect(
    pg: &mut PgConnection,
    issues: &mut BTreeMap<&'static str, u64>,
) -> Result<()> {
    for (label, sql) in [
        (
            "identity_channel_provider_mismatch",
            "SELECT count(*) FROM public.auth_identity_channels c LEFT JOIN public.auth_identities i ON c.identity_id=i.id WHERE i.id IS NULL OR btrim(i.provider_type)<>btrim(c.provider_type) OR (c.provider_type<>'wechat' AND btrim(i.provider_key)<>btrim(c.provider_key))",
        ),
        (
            "invalid_identity_key",
            "SELECT count(*) FROM public.auth_identities WHERE btrim(provider_key)='' OR btrim(provider_subject)=''",
        ),
        (
            "invalid_channel_key",
            "SELECT count(*) FROM public.auth_identity_channels WHERE btrim(provider_key)='' OR btrim(channel)='' OR btrim(channel_app_id)='' OR btrim(channel_subject)=''",
        ),
        (
            "wechat_identity_owner_conflict",
            "SELECT count(*) FROM (SELECT provider_subject FROM public.auth_identities WHERE provider_type='wechat' AND provider_key IN ('wechat','wechat-main') GROUP BY provider_subject HAVING count(DISTINCT user_id)>1) d",
        ),
        (
            "wechat_channel_owner_conflict",
            "SELECT count(*) FROM (SELECT channel,channel_app_id,channel_subject FROM public.auth_identity_channels c JOIN public.auth_identities i ON c.identity_id=i.id WHERE c.provider_type='wechat' AND c.provider_key IN ('wechat','wechat-main') GROUP BY channel,channel_app_id,channel_subject HAVING count(DISTINCT i.user_id)>1) d",
        ),
    ] {
        let n: i64 = sqlx::query_scalar(sql)
            .fetch_one(&mut *pg)
            .await
            .context("cannot verify identity ownership in source snapshot")?;
        if n > 0 {
            issues.insert(label, n as u64);
        }
    }
    Ok(())
}
pub(super) async fn copy_identity(
    store: &easyapi::Store,
    dest: &mut sqlx::SqliteConnection,
    raw: &[u8],
) -> Result<()> {
    let r: Value = serde_json::from_slice(raw).context("invalid source identity record")?;
    let text = |k: &str| r[k].as_str().context("missing identity field");
    let kind = text("provider_type")?;
    if matches!(kind, "github" | "google") {
        let id = text("id")?;
        let owner = text("user_id")?;
        let key = text("provider_key")?;
        let subject = text("provider_subject")?;
        let verified = r["verified_at"].as_str();
        let mut metadata = serde_json::Map::new();
        for field in [
            "email",
            "email_verified",
            "login",
            "username",
            "display_name",
            "avatar_url",
        ] {
            if let Some(v) = r["metadata"].get(field)
                && (v.is_string() || field == "email_verified" && v.is_boolean())
            {
                metadata.insert(field.to_owned(), v.clone());
            }
        }
        let metadata = serde_json::to_string(&metadata)?;
        sqlx::query("INSERT INTO email_oauth_identities(identity_id,user_id,provider_type,provider_key,provider_subject,verified_at,metadata) VALUES(?,?,?,?,?,?,?)")
            .bind(id).bind(owner).bind(kind).bind(key).bind(subject).bind(verified).bind(&metadata)
            .execute(&mut *dest).await.context("cannot project email OAuth identity")?;
        let matches: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM email_oauth_identities WHERE provider_type=? AND provider_key=? AND provider_subject=? AND identity_id=? AND user_id=? AND verified_at IS ? AND metadata=?)")
            .bind(kind).bind(key).bind(subject).bind(id).bind(owner).bind(verified).bind(metadata)
            .fetch_one(dest).await?;
        anyhow::ensure!(matches, "email OAuth identity ownership mismatch");
        return Ok(());
    }
    let provider = text("provider_type")?.trim().to_ascii_lowercase();
    if matches!(
        provider.as_str(),
        "oidc" | "wechat" | "dingtalk" | "linuxdo"
    ) {
        let metadata = |keys: &[&str]| {
            keys.iter().find_map(|k| {
                r["metadata"][k]
                    .as_str()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
            })
        };
        let display = metadata(&[
            "display_name",
            "suggested_display_name",
            "username",
            "name",
            "nickname",
            "email",
        ])
        .unwrap_or(text("provider_subject")?.trim());
        let avatar =
            metadata(&["avatar_url", "suggested_avatar_url", "headimgurl"]).unwrap_or_default();
        let sort_time = ["verified_at", "updated_at", "created_at"]
            .iter()
            .filter_map(|key| r[key].as_str())
            .map(chrono::DateTime::parse_from_rfc3339)
            .find(|v| !matches!(v, Ok(t) if t.timestamp_micros() == -62_135_596_800_000_000))
            .context("missing profile identity timestamp")??;
        sqlx::query("INSERT INTO profile_identity_sources(identity_id,user_id,provider,provider_key,sort_time_us,display_name_hash,avatar_url_hash) VALUES(?,?,?,?,?,?,?)")
            .bind(text("id")?).bind(text("user_id")?).bind(provider).bind(text("provider_key")?.trim())
            .bind(sort_time.timestamp_micros()).bind(Sha256::digest(display).to_vec()).bind(Sha256::digest(avatar).to_vec())
            .execute(&mut *dest).await.context("cannot project profile identity source")?;
        if kind == "oidc" {
            store.project_legacy_oidc_identity(dest, raw).await?;
        }
        if kind == "dingtalk" {
            store.project_legacy_dingtalk_identity(dest, raw).await?;
        }
        if kind == "wechat" {
            store.project_legacy_wechat_identity(dest, raw).await?;
        }
        return Ok(());
    }
    if provider != "email" {
        return Ok(());
    }
    let login_identity = r["provider_type"] == "email" && r["provider_key"] == "email";
    let verified = r["verified_at"].as_str();
    let sort_time = verified
        .or(r["updated_at"].as_str())
        .or(r["created_at"].as_str())
        .context("missing email identity timestamp")?;
    sqlx::query("INSERT INTO profile_email_identities(identity_id,user_id,provider_key,subject,display_email,verified_at,sort_time,login_identity) VALUES(?,?,?,?,?,?,?,?)")
        .bind(text("id")?).bind(text("user_id")?).bind(text("provider_key")?.trim()).bind(text("provider_subject")?.trim())
        .bind(r["metadata"]["email"].as_str().unwrap_or_default().trim()).bind(verified).bind(sort_time).bind(login_identity)
        .execute(&mut *dest).await.context("cannot project email profile identity")?;
    if kind == "email" {
        store.project_admin_email_document(dest, raw).await?;
    }
    let source = match r["metadata"]["source"].as_str().map(str::trim) {
        Some("auth_service_email_bind") => "auth_service_email_bind",
        Some("auth_service_dual_write") => "auth_service_dual_write",
        Some("auth_service_login_backfill") => "auth_service_login_backfill",
        _ => "legacy",
    };
    if !login_identity {
        if source != "legacy" {
            sqlx::query("INSERT INTO profile_email_binding_evidence(identity_id) VALUES(?)")
                .bind(text("id")?)
                .execute(dest)
                .await
                .context("cannot project email binding evidence")?;
        }
        return Ok(());
    }
    sqlx::query("INSERT INTO email_login_identities(subject,user_id,identity_id,verified_at,source) VALUES(?,?,?,?,?)")
        .bind(text("provider_subject")?).bind(text("user_id")?).bind(text("id")?).bind(r["verified_at"].as_str()).bind(source).execute(dest).await.context("cannot reconcile projected email identity")?;
    Ok(())
}
