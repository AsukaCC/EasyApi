//! The creation dialog exchanges a caller-supplied token without touching a stored account.
pub(super) mod browser;
mod sessions;
use super::{Error, oauth_response, refresh::openai};
use crate::{
    Store, admin_compliance,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::{Response, Result},
};
use serde::Deserialize;
pub(crate) use sessions::OpenAiSessions;
use sqlx::SqliteConnection;

pub(super) async fn authorized(
    db: &mut SqliteConnection,
    actor: &AdminCredential,
    permission: ScopedPermission,
) -> Result<bool> {
    let (owner, reader) = actor.access_on(db, permission).await?;
    if !admin_compliance::accepted_on(db, &owner)
        .await
        .map_err(Error::from)?
    {
        return Err(admin_compliance::locked().into());
    }
    Ok(reader.restricted)
}

#[derive(Default, Deserialize)]
struct Refresh {
    refresh_token: Option<String>,
    rt: Option<String>,
    client_id: Option<String>,
    proxy_id: Option<String>,
}

impl Refresh {
    fn token(&self) -> super::Result<&str> {
        [self.refresh_token.as_deref(), self.rt.as_deref()]
            .into_iter()
            .flatten()
            .map(str::trim)
            .find(|v| !v.is_empty())
            .ok_or(Error::Bad("refresh_token is required"))
    }
}

async fn proxy(
    store: &Store,
    db: &mut SqliteConnection,
    raw: Option<&str>,
    restricted: bool,
) -> super::Result<Option<reqwest::Url>> {
    let Some(raw) = raw else { return Ok(None) };
    if restricted {
        return proxies::active_oauth_proxy_url(db, &store.1, raw)
            .await
            .map(Some);
    }
    proxies::oauth_proxy_url(db, &store.1, raw).await
}

pub(super) async fn refresh(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> Result<Response> {
    let input = serde_json::from_slice::<Option<Refresh>>(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?
        .unwrap_or_default();
    let token = input.token()?;
    let client_id = input
        .client_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(openai::CLIENT_ID);
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let permission = ScopedPermission::OpenAITokensRefresh;
    let restricted = authorized(&mut tx, &actor, permission).await?;
    let url = proxy(&store, &mut tx, input.proxy_id.as_deref(), restricted).await?;
    tx.commit().await.map_err(Error::from)?;
    let result = async {
        let client = oauth_response::client(url.as_ref().map(reqwest::Url::as_str))?;
        openai::caller_exchange(&client, token, client_id, url.is_some()).await
    }
    .await;
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let now_restricted = authorized(&mut tx, &actor, permission).await?;
    if now_restricted && proxy(&store, &mut tx, input.proxy_id.as_deref(), true).await? != url {
        return Err(Error::Bad("代理不可用").into());
    }
    tx.commit().await.map_err(Error::from)?;
    let info = result.map_err(|error| {
        if restricted || now_restricted {
            Error::ProxyFailure(StatusCode::BAD_GATEWAY, "", "调用方令牌刷新失败")
        } else {
            error
        }
    })?;
    Ok(proxies::success(info.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn caller_token_prefers_nonblank_primary_and_trims_alias() {
        for (body, expected) in [
            (json!({"refresh_token":" primary ","rt":"alias"}), "primary"),
            (json!({"refresh_token":" ","rt":" alias "}), "alias"),
            (json!({"refresh_token":null,"rt":"alias"}), "alias"),
        ] {
            let input: Refresh = serde_json::from_value(body).unwrap();
            assert_eq!(input.token().ok(), Some(expected));
        }
    }
}
