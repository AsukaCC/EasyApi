use super::Error;
use crate::Store;
use chacha20poly1305::{
    XNonce,
    aead::{Aead, Payload},
};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;
use zeroize::Zeroizing;
#[cfg(feature = "legacy-postgres")]
mod import;

const AAD: &str = "wechat_connect_settings";
const NAMES: &[&str] = &[
    "wechat_connect_enabled",
    "wechat_connect_open_enabled",
    "wechat_connect_mp_enabled",
    "wechat_connect_mobile_enabled",
    "wechat_connect_app_id",
    "wechat_connect_app_secret",
    "wechat_connect_open_app_id",
    "wechat_connect_open_app_secret",
    "wechat_connect_mp_app_id",
    "wechat_connect_mp_app_secret",
    "wechat_connect_mobile_app_id",
    "wechat_connect_mobile_app_secret",
    "wechat_connect_mode",
    "wechat_connect_scopes",
    "wechat_connect_redirect_url",
    "wechat_connect_frontend_redirect_url",
];
pub(super) type Patch = BTreeMap<&'static str, Zeroizing<String>>;
type Fields = BTreeMap<String, String>;

impl Store {
    pub(crate) async fn wechat_binding_available(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<bool, crate::auth::Error> {
        let fields = load(self, db)
            .await
            .map_err(|_| crate::auth::Error::Unavailable)?;
        let enabled = get(&fields, "wechat_connect_enabled");
        if enabled.trim().is_empty() {
            return Ok(true);
        }
        if enabled != "true" {
            return Ok(false);
        }
        let open = get(&fields, "wechat_connect_open_enabled").trim();
        let mp = get(&fields, "wechat_connect_mp_enabled").trim();
        let mobile = get(&fields, "wechat_connect_mobile_enabled").trim();
        if open.is_empty() && mp.is_empty() && mobile.is_empty() {
            return Ok(!get(&fields, "wechat_connect_mode")
                .trim()
                .eq_ignore_ascii_case("mobile"));
        }
        Ok(open == "true" || mp == "true")
    }

    pub(crate) async fn wechat_payment_app(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<Option<String>, sqlx::Error> {
        Ok(self
            .wechat_payment_credentials(db)
            .await?
            .map(|(app, _)| app))
    }
    pub(crate) async fn wechat_payment_credentials(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<Option<(String, Zeroizing<String>)>, sqlx::Error> {
        let fields = load(self, db)
            .await
            .map_err(|_| sqlx::Error::Protocol("WeChat settings unavailable".into()))?;
        Ok((get(&fields, "wechat_connect_enabled") == "true"
            && get(&fields, "wechat_connect_mp_enabled") == "true"
            && !get(&fields, "wechat_connect_mp_app_id").is_empty()
            && !get(&fields, "wechat_connect_mp_app_secret").is_empty())
        .then(|| {
            (
                get(&fields, "wechat_connect_mp_app_id").to_owned(),
                Zeroizing::new(get(&fields, "wechat_connect_mp_app_secret").to_owned()),
            )
        }))
    }
}

pub(super) fn take_changes(body: &mut Map<String, Value>) -> Result<Patch, Error> {
    let mut patch = Patch::new();
    for &name in NAMES {
        let Some(value) = body.remove(name) else {
            continue;
        };
        let raw = match value {
            Value::Null => continue,
            Value::Bool(b) if name.ends_with("_enabled") => b.to_string(),
            Value::String(s) if !name.ends_with("_enabled") => s,
            _ => return Err(Error::BadInput),
        };
        let raw = Zeroizing::new(raw);
        if name.ends_with("_secret") && raw.trim().is_empty() {
            continue;
        }
        patch.insert(name, Zeroizing::new(raw.trim().into()));
    }
    Ok(patch)
}

async fn load(store: &Store, db: &mut SqliteConnection) -> Result<Fields, Error> {
    let blob: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM wechat_connect_settings WHERE singleton=1")
            .fetch_optional(db)
            .await?;
    let Some(blob) = blob else {
        return Ok(Fields::new());
    };
    let (nonce, msg) = blob.split_at_checked(24).ok_or(Error::Unavailable)?;
    let bytes = Zeroizing::new(
        store
            .1
            .email_oauth
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    aad: AAD.as_bytes(),
                    msg,
                },
            )
            .map_err(|_| Error::Unavailable)?,
    );
    serde_json::from_slice(&bytes).map_err(|_| Error::Unavailable)
}

fn get<'a>(fields: &'a Fields, name: &str) -> &'a str {
    fields.get(name).map(String::as_str).unwrap_or("")
}

fn fill(fields: &mut Fields, name: &str, default: &str) {
    if get(fields, name).is_empty() {
        fields.insert(name.into(), default.into());
    }
}

fn normalize(fields: &mut Fields) -> Result<(), Error> {
    if get(fields, "wechat_connect_enabled") != "true" {
        return Ok(());
    }
    let active = |mode: &str| get(fields, &format!("wechat_connect_{mode}_enabled")) == "true";
    let (open, mp, mobile) = (active("open"), active("mp"), active("mobile"));
    if mp && mobile {
        return Err(Error::WechatInput(
            "WeChat Official Account and Mobile App cannot be enabled at the same time",
        ));
    }
    let default = if mp {
        "mp"
    } else if mobile {
        "mobile"
    } else {
        "open"
    };
    fill(fields, "wechat_connect_mode", default);
    let mode = get(fields, "wechat_connect_mode").to_ascii_lowercase();
    if !matches!(mode.as_str(), "open" | "mp" | "mobile") {
        return Err(Error::WechatInput(
            "WeChat mode must be open, mp, or mobile",
        ));
    }
    fields.insert("wechat_connect_mode".into(), mode.clone());
    if !open && !mp && !mobile {
        fields.insert(format!("wechat_connect_{mode}_enabled"), "true".into());
    }
    let legacy_id = get(fields, "wechat_connect_app_id").to_owned();
    let legacy_secret = Zeroizing::new(get(fields, "wechat_connect_app_secret").to_owned());
    for (channel, id_error, secret_error) in [
        (
            "open",
            "WeChat PC App ID is required when enabled",
            "WeChat PC App Secret is required when enabled",
        ),
        (
            "mp",
            "WeChat Official Account App ID is required when enabled",
            "WeChat Official Account App Secret is required when enabled",
        ),
        (
            "mobile",
            "WeChat Mobile App ID is required when enabled",
            "WeChat Mobile App Secret is required when enabled",
        ),
    ] {
        let id = format!("wechat_connect_{channel}_app_id");
        let secret = format!("wechat_connect_{channel}_app_secret");
        fill(fields, &id, &legacy_id);
        fill(fields, &secret, &legacy_secret);
        if get(fields, &format!("wechat_connect_{channel}_enabled")) == "true" {
            if get(fields, &id).is_empty() {
                return Err(Error::WechatInput(id_error));
            }
            if get(fields, &secret).is_empty() {
                return Err(Error::WechatInput(secret_error));
            }
        }
    }
    let mp = get(fields, "wechat_connect_mp_enabled") == "true";
    fill(
        fields,
        "wechat_connect_scopes",
        if mp || mode == "mp" {
            "snsapi_userinfo"
        } else if mode == "mobile" {
            ""
        } else {
            "snsapi_login"
        },
    );
    if mp || get(fields, "wechat_connect_open_enabled") == "true" {
        let url = get(fields, "wechat_connect_redirect_url");
        if url.is_empty() {
            return Err(Error::WechatInput(
                "WeChat Redirect URL is required when web oauth is enabled",
            ));
        }
        if !absolute(url) {
            return Err(Error::WechatInput(
                "WeChat Redirect URL must be an absolute http(s) URL",
            ));
        }
        fill(
            fields,
            "wechat_connect_frontend_redirect_url",
            "/auth/wechat/callback",
        );
        let url = get(fields, "wechat_connect_frontend_redirect_url");
        if url.contains(['\r', '\n'])
            || !(url.starts_with('/') && !url.starts_with("//") || absolute(url))
        {
            return Err(Error::WechatInput(
                "WeChat Frontend Redirect URL is invalid",
            ));
        }
    }
    Ok(())
}

fn absolute(url: &str) -> bool {
    !url.contains(['\r', '\n'])
        && reqwest::Url::parse(url)
            .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

pub(super) async fn read(
    store: &Store,
    db: &mut SqliteConnection,
    admin: bool,
) -> Result<Map<String, Value>, Error> {
    let fields = load(store, db).await?;
    let mut out = Map::new();
    if admin {
        for &name in NAMES {
            let raw = get(&fields, name);
            if name.ends_with("_secret") {
                out.insert(format!("{name}_configured"), (!raw.is_empty()).into());
            } else if name.ends_with("_enabled") {
                out.insert(name.into(), (raw == "true").into());
            } else {
                let text = match (name, raw) {
                    ("wechat_connect_mode", "") => "open",
                    ("wechat_connect_frontend_redirect_url", "") => "/auth/wechat/callback",
                    ("wechat_connect_scopes", "")
                        if get(&fields, "wechat_connect_mode") != "mobile" =>
                    {
                        "snsapi_login"
                    }
                    _ => raw,
                };
                out.insert(name.into(), text.into());
            }
        }
    } else {
        let enabled = get(&fields, "wechat_connect_enabled") == "true";
        let mut web_enabled = false;
        for mode in ["open", "mp", "mobile"] {
            let active = enabled
                && get(&fields, &format!("wechat_connect_{mode}_enabled")) == "true"
                && !get(&fields, &format!("wechat_connect_{mode}_app_id")).is_empty()
                && !get(&fields, &format!("wechat_connect_{mode}_app_secret")).is_empty();
            web_enabled |= active && mode != "mobile";
            out.insert(format!("wechat_oauth_{mode}_enabled"), active.into());
        }
        out.insert("wechat_oauth_enabled".into(), web_enabled.into());
    }
    Ok(out)
}

pub(super) async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    patch: &Patch,
) -> Result<Vec<&'static str>, Error> {
    if patch.is_empty() {
        return Ok(vec![]);
    }
    let mut fields = load(store, db).await?;
    let mut changed = Vec::new();
    for (&name, value) in patch {
        if get(&fields, name) != value.as_str() {
            fields.insert(name.into(), value.to_string());
            changed.push(name);
        }
    }
    if !changed.is_empty() {
        normalize(&mut fields)?;
        let plain = Zeroizing::new(serde_json::to_string(&fields).map_err(|_| Error::Unavailable)?);
        let blob = super::email_oauth::seal(store, AAD, &plain)?;
        sqlx::query("INSERT INTO wechat_connect_settings(singleton,envelope) VALUES(1,?) ON CONFLICT(singleton) DO UPDATE SET envelope=excluded.envelope").bind(blob).execute(db).await?;
    }
    Ok(changed)
}

pub(crate) struct WebAuthorization {
    pub secret: Zeroizing<String>,
    pub union_required: bool,
    pub app_id: String,
    pub scope: &'static str,
    pub redirect: String,
}

fn validate_web_settings(fields: &Fields) -> Result<(), crate::auth::Error> {
    use crate::auth::Error as AuthError;
    let active = |m: &str| get(fields, &format!("wechat_connect_{m}_enabled")) == "true";
    if get(fields, "wechat_connect_enabled") != "true" || !(active("open") || active("mp")) {
        return Err(AuthError::WechatDisabled);
    }
    for (name, id_error, secret_error) in [
        (
            "open",
            "wechat oauth pc app id not configured",
            "wechat oauth pc app secret not configured",
        ),
        (
            "mp",
            "wechat oauth official account app id not configured",
            "wechat oauth official account app secret not configured",
        ),
        (
            "mobile",
            "wechat oauth mobile app id not configured",
            "wechat oauth mobile app secret not configured",
        ),
    ] {
        if active(name) {
            if get(fields, &format!("wechat_connect_{name}_app_id")).is_empty() {
                return Err(AuthError::OAuthConfig(id_error));
            }
            if get(fields, &format!("wechat_connect_{name}_app_secret")).is_empty() {
                return Err(AuthError::OAuthConfig(secret_error));
            }
        }
    }
    let redirect = get(fields, "wechat_connect_redirect_url");
    if !redirect.is_empty() && !absolute(redirect) {
        return Err(AuthError::OAuthConfig("wechat oauth redirect url invalid"));
    }
    let front = get(fields, "wechat_connect_frontend_redirect_url");
    if !front.is_empty()
        && !(front.starts_with('/')
            && !front.starts_with("//")
            && !front.contains(['\r', '\n', '\\'])
            || absolute(front))
    {
        return Err(AuthError::OAuthConfig(
            "wechat oauth frontend redirect url invalid",
        ));
    }
    Ok(())
}

impl Store {
    pub(crate) async fn wechat_frontend_callback(&self) -> String {
        let fallback = "/auth/wechat/callback";
        let Ok(mut db) = self.0.acquire().await else {
            return fallback.into();
        };
        let Ok(fields) = load(self, &mut db).await else {
            return fallback.into();
        };
        let front = get(&fields, "wechat_connect_frontend_redirect_url");
        if !front.is_empty() && validate_web_settings(&fields).is_ok() {
            front.into()
        } else {
            fallback.into()
        }
    }

    pub(crate) async fn wechat_web_authorization(
        &self,
        mode: &str,
        headers: &axum::http::HeaderMap,
    ) -> Result<WebAuthorization, crate::auth::Error> {
        use crate::auth::Error as AuthError;
        let mut tx = self.0.begin().await?;
        let fields = load(self, &mut tx)
            .await
            .map_err(|_| AuthError::Unavailable)?;
        validate_web_settings(&fields)?;
        let active = |m: &str| get(&fields, &format!("wechat_connect_{m}_enabled")) == "true";
        let redirect = get(&fields, "wechat_connect_redirect_url");
        if !active(mode) {
            return Err(AuthError::WechatDisabled);
        }
        let redirect = if redirect.is_empty() {
            let base: String =
                sqlx::query_scalar("SELECT api_base_url FROM panel_settings WHERE singleton=1")
                    .fetch_one(&mut *tx)
                    .await?;
            crate::auth::wechat_oauth::callback_url(
                &base,
                headers,
                "/api/v1/auth/oauth/wechat/callback",
            )
            .ok_or(AuthError::OAuthConfig(
                "wechat oauth redirect url not configured",
            ))?
        } else {
            redirect.to_owned()
        };
        let scope = match mode {
            "mp" if get(&fields, "wechat_connect_mode") == "mp"
                && get(&fields, "wechat_connect_scopes") == "snsapi_base" =>
            {
                "snsapi_base"
            }
            "mp" => "snsapi_userinfo",
            _ => "snsapi_login",
        };
        tx.commit().await?;
        Ok(WebAuthorization {
            secret: Zeroizing::new(
                get(&fields, &format!("wechat_connect_{mode}_app_secret")).to_owned(),
            ),
            union_required: active("mp") && active("open"),
            app_id: get(&fields, &format!("wechat_connect_{mode}_app_id")).to_owned(),
            scope,
            redirect,
        })
    }
}
