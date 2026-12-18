use crate::{
    Store,
    auth::{Error, Identity},
};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Binding {
    identity_id: String,
    provider_key: String,
    envelope: Option<Vec<u8>>,
    bound_count: i64,
}

#[derive(Clone, Copy)]
pub(super) enum BindingProvider {
    Oidc,
    Dingtalk,
    Wechat,
}

impl Store {
    pub(in crate::auth) async fn add_connect_summary(
        &self,
        db: &mut SqliteConnection,
        user: &Identity,
        profile: &mut Value,
        provider: BindingProvider,
    ) -> Result<(), Error> {
        let name = match provider {
            BindingProvider::Wechat => "wechat",
            BindingProvider::Dingtalk => "dingtalk",
            BindingProvider::Oidc => "oidc",
        };
        // Old candidates may have the original profile projection but no encrypted details.
        let primary: Option<Binding> = sqlx::query_as(
            "SELECT p.identity_id,p.provider_key,coalesce(o.envelope,d.envelope,w.envelope) AS envelope,count(*) OVER () AS bound_count
             FROM profile_identity_sources p LEFT JOIN oidc_oauth_identities o ON p.provider='oidc' AND o.identity_id=p.identity_id
             LEFT JOIN dingtalk_oauth_identities d ON p.provider='dingtalk' AND d.identity_id=p.identity_id
             LEFT JOIN wechat_oauth_identities w ON p.provider='wechat' AND w.identity_id=p.identity_id
             WHERE p.user_id=? AND p.provider=?
             ORDER BY p.sort_time_us DESC,p.provider_key,p.identity_id LIMIT 1",
        )
        .bind(&user.id).bind(name)
        .fetch_optional(&mut *db)
        .await?;
        let bound = primary.is_some();
        let mut summary = json!({"provider":name,"bound":bound,"bound_count":0,"can_bind":false,"can_unbind":false});
        if let Some(p) = primary {
            summary["bound_count"] = p.bound_count.into();
            summary["provider_key"] = p.provider_key.as_str().into();
            if let Some(blob) = p.envelope {
                let bytes =
                    self.archive_open(&format!("{name}/identity/{}", p.identity_id), &blob)?;
                let doc: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Unavailable)?;
                if doc["user_id"] != user.id
                    || doc["id"] != p.identity_id
                    || doc["provider_type"] != name
                    || doc["provider_key"].as_str().map(str::trim) != Some(p.provider_key.as_str())
                {
                    return Err(Error::Unavailable);
                }
                let subject = doc["provider_subject"]
                    .as_str()
                    .ok_or(Error::Unavailable)?
                    .trim();
                let display = [
                    "display_name",
                    "suggested_display_name",
                    "username",
                    "name",
                    "nickname",
                    "email",
                ]
                .iter()
                .filter_map(|key| doc["metadata"][key].as_str())
                .map(str::trim)
                .find(|s| !s.is_empty())
                .unwrap_or(subject);
                summary["display_name"] = display.into();
                if let Some(avatar) = ["avatar_url", "suggested_avatar_url", "headimgurl"]
                    .iter()
                    .filter_map(|key| doc["metadata"][key].as_str())
                    .map(str::trim)
                    .find(|value| !value.is_empty())
                {
                    summary["avatar_url"] = avatar.into();
                }
                summary["subject_hint"] = crate::auth::email_summary::mask_opaque(subject).into();
                if let Some(stamp) = doc["verified_at"].as_str() {
                    let time = chrono::DateTime::parse_from_rfc3339(stamp)
                        .map_err(|_| Error::Unavailable)?;
                    summary["verified_at"] = time
                        .to_utc()
                        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
                        .into();
                }
            }
            let other = crate::auth::unbind::another_method(db, user, name).await?;
            summary["can_unbind"] = other.into();
            let (key, note) = if other {
                ("canUnbind", "You can unbind this sign-in method.")
            } else {
                (
                    "bindAnotherBeforeUnbind",
                    "Bind another sign-in method before unbinding.",
                )
            };
            summary["note_key"] = format!("profile.authBindings.notes.{key}").into();
            summary["note"] = note.into();
        } else {
            // The fixed upstream hides the action only for an explicitly disabled provider.
            let available = match provider {
                BindingProvider::Wechat => self.wechat_binding_available(db).await?,
                BindingProvider::Dingtalk => self.dingtalk_binding_available(db).await?,
                BindingProvider::Oidc => sqlx::query_scalar(
                    "SELECT coalesce(oidc_connect_enabled,1) FROM panel_settings WHERE singleton=1",
                )
                .fetch_one(&mut *db)
                .await?,
            };
            if available {
                summary["can_bind"] = true.into();
                summary["bind_start_path"] = format!("/api/v1/auth/oauth/{name}/bind/start?intent=bind_current_user&redirect=%2Fsettings%2Fprofile").into();
            }
        }
        profile[format!("{name}_bound")] = bound.into();
        for field in ["identities", "auth_bindings", "identity_bindings"] {
            profile[field][name] = summary.clone();
        }
        Ok(())
    }
}
