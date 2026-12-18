//! Standard xAI browser authorization-code grant with S256 PKCE.
use super::*;
use crate::{
    accounts::pkce::Pkce,
    auth::scoped::{AdminCredential, ScopedPermission},
};
use axum::response::Result as HttpResult;
use reqwest::Url;
use serde::Serialize;
use serde_json::json;
use subtle::ConstantTimeEq;

const ABSENT: Error = Error::ProxyFailure(
    StatusCode::BAD_REQUEST,
    "GROK_OAUTH_SESSION_NOT_FOUND",
    "session not found or expired",
);
const USED: Error = Error::ProxyFailure(
    StatusCode::BAD_REQUEST,
    "GROK_OAUTH_SESSION_ALREADY_USED",
    "oauth session has already been used",
);
const BAD_STATE: Error = Error::ProxyFailure(
    StatusCode::BAD_REQUEST,
    "GROK_OAUTH_INVALID_STATE",
    "invalid oauth state",
);

async fn owner_on(db: &mut SqliteConnection, actor: &AdminCredential) -> HttpResult<String> {
    let owner = actor.actor_on(db, ScopedPermission::FullAccess).await?;
    if !crate::admin_compliance::accepted_on(db, &owner)
        .await
        .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    Ok(owner)
}

#[derive(Default, Deserialize)]
struct Start {
    proxy_id: Option<String>,
    redirect_uri: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Session {
    state: String,
    verifier: String,
    redirect: String,
    client: String,
    proxy_id: Option<String>,
    proxy_tag: Option<Vec<u8>>,
}

async fn proxy_on(
    db: &mut SqliteConnection,
    store: &Store,
    id: Option<&str>,
) -> Result<Option<Url>> {
    match id {
        Some(id) => proxies::oauth_proxy_url(db, &store.1, id)
            .await?
            .map(Some)
            .ok_or(MISSING_PROXY),
        None => Ok(None),
    }
}

fn proxy_tag(store: &Store, proxy: Option<&Url>) -> Option<Vec<u8>> {
    proxy.map(|url| crypto::tag(&store.1, b"grok-oauth/proxy", url.as_str().as_bytes()))
}

impl Session {
    async fn insert(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        owner: &str,
        id: &str,
    ) -> Result<()> {
        let envelope = crypto::seal_bytes(
            &store.1,
            &format!("grok-oauth/{id}"),
            &serde_json::to_vec(self).map_err(|_| Error::Storage)?,
        )?;
        sqlx::query(
            "INSERT INTO grok_oauth_sessions(session_id,owner_id,envelope,expires_at)
             VALUES(?,?,?,unixepoch()+1800)",
        )
        .bind(id)
        .bind(owner)
        .bind(envelope)
        .execute(db)
        .await?;
        Ok(())
    }
}

pub(in crate::accounts) async fn start(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Bytes,
) -> HttpResult<Response> {
    let input = serde_json::from_slice::<Start>(&body).unwrap_or_default();
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let owner = owner_on(&mut tx, &actor).await?;
    let selected = proxy_on(&mut tx, &store, input.proxy_id.as_deref()).await?;
    let (pkce, nonce) = Pkce::grok()?;
    let redirect = input
        .redirect_uri
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| env("XAI_OAUTH_REDIRECT_URI", REDIRECT_URI));
    let client = env("XAI_OAUTH_CLIENT_ID", CLIENT_ID);
    let scope = env(
        "XAI_OAUTH_SCOPE",
        "openid profile email offline_access grok-cli:access api:access",
    );
    let mut auth = endpoint("XAI_OAUTH_AUTHORIZE_URL", AUTHORIZE_URL).map_err(|_| {
        Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "GROK_OAUTH_INVALID_AUTHORIZE_URL",
            "invalid authorize url",
        )
    })?;
    // Configured query parameters may exist, but must not shadow the grant parameters.
    let params = [
        ("response_type", "code"),
        ("client_id", &client),
        ("redirect_uri", &redirect),
        ("scope", &scope),
        ("state", &pkce.state),
        ("nonce", &nonce),
        ("code_challenge", &pkce.challenge),
        ("code_challenge_method", "S256"),
        ("plan", "generic"),
        ("referrer", "sub2api"),
    ];
    let extra: Vec<_> = auth
        .query_pairs()
        .filter(|(name, _)| !params.iter().any(|(key, _)| key == name))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    auth.set_query(None);
    auth.query_pairs_mut()
        .extend_pairs(extra)
        .extend_pairs(params);
    let session = Session {
        state: pkce.state,
        verifier: pkce.verifier,
        client,
        redirect,
        proxy_id: input.proxy_id,
        proxy_tag: proxy_tag(&store, selected.as_ref()),
    };
    session
        .insert(&store, &mut tx, &owner, &pkce.session_id)
        .await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(private_reply(
        json!({"session_id":pkce.session_id,"state":session.state,"auth_url":auth.as_str()}),
    ))
}

#[derive(Deserialize)]
pub(in crate::accounts) struct Callback {
    session_id: String,
    code: String,
    state: Option<String>,
    redirect_uri: Option<String>,
    pub(in crate::accounts) proxy_id: Option<String>,
}

fn callback_fields(query: &str, skip_invalid: bool) -> Option<(String, String)> {
    let mut code = None;
    let mut state = None;
    for field in query.split('&') {
        // Go's URL.Query skips invalid fields. Standalone ParseQuery requires
        // the entire query to be valid before its values are used.
        if field.contains(';')
            || field.split('%').skip(1).any(|part| {
                !part
                    .as_bytes()
                    .get(..2)
                    .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
            })
        {
            if skip_invalid {
                continue;
            }
            return None;
        }
        if let Some((key, value)) = form_urlencoded::parse(field.as_bytes()).next() {
            match key.as_ref() {
                "code" if code.is_none() => code = Some(value.trim().to_owned()),
                "state" if state.is_none() => state = Some(value.trim().to_owned()),
                _ => {}
            }
        }
    }
    Some((code.filter(|s| !s.is_empty())?, state.unwrap_or_default()))
}

fn parse_code(raw: &str) -> (String, String) {
    let raw = raw.trim();
    let before_fragment = raw.split('#').next().unwrap_or(raw);
    before_fragment
        .split_once('?')
        .and_then(|(_, query)| callback_fields(query, true))
        .or_else(|| callback_fields(raw.strip_prefix('?').unwrap_or(raw), false))
        .unwrap_or_else(|| (raw.to_owned(), String::new()))
}

struct Claim {
    session: Session,
    code: String,
    proxy: Option<Url>,
    proxy_id: Option<String>,
}

impl Callback {
    async fn claim_on(
        &self,
        store: &Store,
        tx: &mut SqliteConnection,
        owner: &str,
    ) -> Result<Claim> {
        let envelope = sqlx::query_scalar::<_, Option<Vec<u8>>>(
            "SELECT envelope FROM grok_oauth_sessions
             WHERE session_id=? AND owner_id=? AND expires_at>unixepoch()",
        )
        .bind(&self.session_id)
        .bind(owner)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ABSENT)?
        .ok_or(USED)?;
        let session: Session = crypto::open_json(
            &store.1,
            &format!("grok-oauth/{}", &self.session_id),
            &envelope,
        )?;
        let (code, parsed_state) = parse_code(&self.code);
        if code.is_empty() {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "GROK_OAUTH_CODE_REQUIRED",
                "authorization code is required",
            ));
        }
        let state = self
            .state
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&parsed_state);
        if state.is_empty() {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "GROK_OAUTH_STATE_REQUIRED",
                "oauth state is required",
            ));
        }
        if !bool::from(session.state.as_bytes().ct_eq(state.as_bytes())) {
            return Err(BAD_STATE);
        }
        if self
            .redirect_uri
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_some_and(|s| s != session.redirect)
        {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "GROK_OAUTH_REDIRECT_URI_MISMATCH",
                "redirect_uri does not match the OAuth session",
            ));
        }
        let proxy_id = self.proxy_id.clone().or_else(|| session.proxy_id.clone());
        let proxy = proxy_on(tx, store, proxy_id.as_deref()).await?;
        if proxy_id == session.proxy_id && proxy_tag(store, proxy.as_ref()) != session.proxy_tag {
            return Err(CHANGED);
        }
        // Commit consumption before sending the one-use code. A canceled HTTP request cannot re-open the grant.
        sqlx::query("UPDATE grok_oauth_sessions SET envelope=NULL WHERE session_id=?")
            .bind(&self.session_id)
            .execute(&mut *tx)
            .await?;
        Ok(Claim {
            session,
            code,
            proxy,
            proxy_id,
        })
    }

    async fn finish(
        &self,
        store: &Store,
        actor: &AdminCredential,
        access: &ExchangeAccess,
    ) -> HttpResult<()> {
        let mut tx = store
            .0
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(Error::from)?;
        sqlx::query(
            "DELETE FROM grok_oauth_sessions WHERE session_id=? AND owner_id=? AND envelope IS NULL",
        )
        .bind(&self.session_id)
        .bind(&access.owner)
        .execute(&mut *tx)
        .await
        .map_err(Error::from)?;
        let checked = access.check(store, &mut tx, actor).await;
        tx.commit().await.map_err(Error::from)?;
        checked
    }

    pub(in crate::accounts) async fn redeem(
        &self,
        store: &Store,
        actor: &AdminCredential,
    ) -> HttpResult<(dto::Object, ExchangeAccess)> {
        if self.session_id.is_empty() || self.code.is_empty() {
            return Err(Error::Bad("Invalid request: session_id and code are required").into());
        }
        let mut tx = store
            .0
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(Error::from)?;
        let owner = owner_on(&mut tx, actor).await?;
        let claim = self.claim_on(store, &mut tx, &owner).await?;
        tx.commit().await.map_err(Error::from)?;
        let info = async {
            let client = oauth_response::client(claim.proxy.as_ref().map(Url::as_str))?;
            let session = &claim.session;
            grant(
                &client,
                &[
                    ("grant_type", "authorization_code"),
                    ("client_id", &session.client),
                    ("code", &claim.code),
                    ("redirect_uri", &session.redirect),
                    ("code_verifier", &session.verifier),
                ],
                &session.client,
                "",
                Duration::from_secs(30),
                Error::ProxyFailure(
                    StatusCode::BAD_GATEWAY,
                    "GROK_OAUTH_TOKEN_EXCHANGE_FAILED",
                    "Grok token exchange failed",
                ),
            )
            .await
        }
        .await;
        let access = ExchangeAccess {
            owner,
            proxy_id: claim.proxy_id,
            proxy: claim.proxy,
        };
        self.finish(store, actor, &access).await?;
        Ok((info?, access))
    }
}

pub(in crate::accounts) struct ExchangeAccess {
    owner: String,
    proxy_id: Option<String>,
    proxy: Option<Url>,
}

impl ExchangeAccess {
    pub(in crate::accounts) async fn check(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        actor: &AdminCredential,
    ) -> HttpResult<()> {
        if owner_on(db, actor).await? != self.owner {
            return Err(Error::Denied.into());
        }
        if proxy_on(db, store, self.proxy_id.as_deref()).await? != self.proxy {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

pub(in crate::accounts) async fn exchange(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Bytes,
) -> HttpResult<Response> {
    let input: Callback =
        serde_json::from_slice(&body).map_err(|_| Error::Bad("Invalid request"))?;
    let (info, _) = input.redeem(&store, &actor).await?;
    Ok(private_reply(info.into()))
}
