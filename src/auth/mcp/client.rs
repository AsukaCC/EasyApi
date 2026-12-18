use super::*;
use axum::{Extension, extract::State};
use hmac::{Hmac, Mac};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use std::sync::LazyLock;
use zeroize::Zeroizing;

const AAD: &str = "mcp/client-id-key/v1";
const PREFIX: &str = "mcp_client_";
#[derive(Default, Deserialize)]
#[serde(default)]
struct Registration {
    client_name: String,
    token_endpoint_auth_method: String,
    redirect_uris: Vec<String>,
    grant_types: Vec<String>,
    response_types: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Client {
    #[serde(rename = "n")]
    pub name: String,
    #[serde(rename = "r")]
    pub redirects: Vec<String>,
    #[serde(rename = "g")]
    pub grants: Vec<String>,
}
fn redirect_allowed(raw: &str) -> bool {
    if raw.len() > 2048
        || raw.contains(['*', '#', '\\'])
        || raw.bytes().any(|b| b.is_ascii_control())
    {
        return false;
    }
    let Some((scheme, rest)) = raw.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') || reqwest::Url::parse(raw).is_err() {
        return false;
    }
    if scheme.eq_ignore_ascii_case("https") {
        return true;
    }
    let Ok(host) = authority.parse::<axum::http::uri::Authority>() else {
        return false;
    };
    scheme.eq_ignore_ascii_case("http")
        && matches!(
            host.host().to_ascii_lowercase().as_str(),
            "localhost" | "127.0.0.1" | "[::1]"
        )
}
impl Store {
    async fn sign_mcp_client(&self, payload: &str) -> Result<String, Failure> {
        let key = self.mcp_client_key(&mut *self.0.acquire().await?).await?;
        Ok(format!(
            "{PREFIX}{payload}.{}",
            B64.encode(mac(&key, payload).finalize().into_bytes())
        ))
    }
    async fn mcp_client_key(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<Zeroizing<Vec<u8>>, Failure> {
        let blob: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT envelope FROM mcp_client_signing_secret WHERE singleton=1")
                .fetch_optional(db)
                .await?;
        match blob {
            Some(v) => self.archive_open(AAD, &v).map_err(|_| Failure::internal()),
            None => Ok(Zeroizing::new(self.1.mcp_client.to_vec())),
        }
    }

    #[cfg(feature = "legacy-postgres")]
    pub async fn import_mcp_client_key(
        &self,
        db: &mut SqliteConnection,
        key: Option<&[u8]>,
    ) -> anyhow::Result<()> {
        let existing: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT envelope FROM mcp_client_signing_secret WHERE singleton=1")
                .fetch_optional(&mut *db)
                .await?;
        if existing.is_none()
            && let Some(key) = key
        {
            anyhow::ensure!(key.len() >= 32, "invalid MCP signing key length");
            let blob = self
                .archive_seal(AAD, key)
                .map_err(|_| anyhow::anyhow!("cannot seal MCP signing key"))?;
            sqlx::query("INSERT INTO mcp_client_signing_secret VALUES(1,?)")
                .bind(blob)
                .execute(&mut *db)
                .await?;
        }
        if let Some(key) = key {
            let actual = self
                .mcp_client_key(db)
                .await
                .map_err(|_| anyhow::anyhow!("cannot verify MCP signing key"))?;
            anyhow::ensure!(
                actual.as_slice() == key,
                "MCP signing key conflicts with source"
            );
        } else {
            anyhow::ensure!(existing.is_none(), "unexpected MCP signing key");
        }
        Ok(())
    }
}
fn mac(key: &[u8], payload: &str) -> Hmac<Sha256> {
    let mut h = Hmac::new_from_slice(key).expect("HMAC accepts arbitrary key length");
    h.update(payload.as_bytes());
    h
}
pub(super) async fn verify(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Client, Failure> {
    let invalid = || Failure::bad("invalid_client", "Unknown client");
    let signed = id
        .strip_prefix(PREFIX)
        .filter(|_| id.len() <= 2048)
        .ok_or_else(invalid)?;
    let (payload, sig) = signed.rsplit_once('.').ok_or_else(invalid)?;
    let signature = B64.decode(sig).map_err(|_| invalid())?;
    mac(&store.mcp_client_key(db).await?, payload)
        .verify_slice(&signature)
        .map_err(|_| invalid())?;
    let (_, claims) = payload.split_once('.').ok_or_else(invalid)?;
    serde_json::from_slice(&B64.decode(claims).map_err(|_| invalid())?).map_err(|_| invalid())
}
pub(super) async fn register(
    State(store): State<Store>,
    resource: Option<Extension<crate::McpResource>>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Failure> {
    if resource.is_none() {
        return Err(Failure::disabled());
    }
    let input: Registration = read_json(&headers, body, 4096).await.ok_or_else(|| {
        Failure::bad("invalid_request", "A bounded JSON request body is required")
    })?;
    let name = input.client_name.trim();
    let name = if name.is_empty() { "MCP client" } else { name };
    static INVALID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}\p{Co}\p{Zl}\p{Zp}]").unwrap());
    let bad = |msg| Failure::bad("invalid_client_metadata", msg);
    if name.chars().count() > 100 || INVALID.is_match(name) {
        return Err(bad(
            "client_name must contain at most 100 printable characters",
        ));
    }
    if !matches!(input.token_endpoint_auth_method.as_str(), "" | "none") {
        return Err(bad(
            "Only public clients using token_endpoint_auth_method=none are supported",
        ));
    }
    if !(1..=10).contains(&input.redirect_uris.len()) {
        return Err(Failure::bad(
            "invalid_redirect_uri",
            "Register between 1 and 10 redirect URIs",
        ));
    }
    let mut uris = Vec::new();
    for uri in input.redirect_uris {
        if !redirect_allowed(&uri) {
            return Err(Failure::bad(
                "invalid_redirect_uri",
                "Redirect URIs must use HTTPS or HTTP loopback, without fragments, credentials, or wildcards",
            ));
        }
        if !uris.contains(&uri) {
            uris.push(uri);
        }
    }
    let grants = if input.grant_types.is_empty() {
        vec!["authorization_code".into(), "refresh_token".into()]
    } else {
        input.grant_types
    };
    if grants.len() > 2 || !grants.iter().any(|g| g == "authorization_code") {
        return Err(bad("authorization_code is required"));
    }
    if grants
        .iter()
        .any(|g| !matches!(g.as_str(), "authorization_code" | "refresh_token"))
    {
        return Err(bad("Unsupported grant type"));
    }
    if !input.response_types.is_empty() && input.response_types != ["code"] {
        return Err(bad("Only the code response type is supported"));
    }
    let client = Client {
        name: name.into(),
        redirects: uris.iter().map(|u| digest(u)).collect(),
        grants,
    };
    let raw = serde_json::to_vec(&client).map_err(|_| Failure::internal())?;
    let payload = format!("{}.{}", random::<16>()?, B64.encode(raw));
    let id = store.sign_mcp_client(&payload).await?;
    Ok((StatusCode::CREATED,Json(json!({"client_id":id,"client_name":name,"redirect_uris":uris,"grant_types":client.grants,"response_types":["code"],"token_endpoint_auth_method":"none","client_id_issued_at":now_us()/1_000_000}))).into_response())
}
