use super::*;
use axum::{Extension, extract::State};
use sqlx::SqliteConnection;
use subtle::ConstantTimeEq;

pub(super) fn hash(raw: &str) -> String {
    hex::encode(Sha256::digest(raw.as_bytes()))
}
pub(super) fn valid(raw: &str, prefix: &str) -> bool {
    raw.strip_prefix(prefix).is_some_and(|v| {
        v.len() == 43
            && B64
                .decode(v)
                .is_ok_and(|b| b.len() == 32 && B64.encode(b) == v)
    })
}
async fn form(h: &HeaderMap, body: Body, auth_error: &'static str) -> Result<Params, Failure> {
    if !media_type(h, "application/x-www-form-urlencoded") {
        return Err(Failure::bad(
            "invalid_request",
            "Use application/x-www-form-urlencoded",
        ));
    }
    let bytes = to_bytes(body, 16384)
        .await
        .map_err(|_| Failure::bad("invalid_request", "Cannot read OAuth form"))?;
    if bytes.contains(&b';')
        || bytes.iter().enumerate().any(|(i, b)| {
            *b == b'%'
                && !bytes
                    .get(i + 1..i + 3)
                    .is_some_and(|v| v.iter().all(u8::is_ascii_hexdigit))
        })
    {
        return Err(Failure::bad("invalid_request", "Cannot read OAuth form"));
    }
    let f = params(&bytes)?;
    if h.get(header::AUTHORIZATION).is_some_and(|v| !v.is_empty())
        || !get_param(&f, "client_secret").is_empty()
    {
        return Err(Failure::bad("invalid_client", auth_error));
    }
    Ok(f)
}

#[derive(sqlx::FromRow)]
struct Ticket {
    grant_id: String,
    expires_at_us: i64,
    used_at_us: Option<i64>,
    redirect_uri: String,
    code_challenge: String,
}
#[derive(sqlx::FromRow)]
struct Grant {
    client_id: String,
    resource: String,
    expires_at_us: i64,
    revoked_at_us: Option<i64>,
    scope: String,
    token_version: i64,
    email: String,
    password_hash: String,
    version: i64,
    role: String,
    active: bool,
}
const INVALID: &str = "Authorization is no longer valid";
fn invalid(msg: &'static str) -> Failure {
    Failure::bad("invalid_grant", msg)
}
async fn issue(
    db: &mut SqliteConnection,
    grant: &str,
    kind: &str,
    expiry: i64,
) -> Result<String, Failure> {
    let prefix = if kind == "refresh" {
        "mcp_rt_"
    } else {
        "mcp_at_"
    };
    let raw = format!("{prefix}{}", random::<32>()?);
    sqlx::query(
        "INSERT INTO mcp_oauth_credentials(key_hash,grant_id,kind,expires_at_us) VALUES(?,?,?,?)",
    )
    .bind(hash(&raw))
    .bind(grant)
    .bind(kind)
    .bind(expiry)
    .execute(db)
    .await?;
    Ok(raw)
}
pub(super) async fn exchange(
    State(store): State<Store>,
    resource: Option<Extension<crate::McpResource>>,
    h: HeaderMap,
    body: Body,
) -> Result<Json<serde_json::Value>, Failure> {
    let resource = resource.ok_or_else(Failure::disabled)?.0;
    let f = form(
        &h,
        body,
        "Only public clients using token_endpoint_auth_method=none are supported",
    )
    .await?;
    exchange_form(&store, &f, resource.url()).await
}

async fn exchange_form(
    store: &Store,
    f: &Params,
    resource: &str,
) -> Result<Json<serde_json::Value>, Failure> {
    let read = |k| get_param(f, k);
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let client = client::verify(store, &mut tx, read("client_id")).await?;
    if !valid_scope(read("scope")) {
        return Err(Failure::bad(
            "invalid_scope",
            "Only the mcp OAuth scope is supported",
        ));
    }
    let kind = read("grant_type");
    if !matches!(kind, "authorization_code" | "refresh_token") {
        return Err(Failure::bad(
            "unsupported_grant_type",
            "Unsupported grant type",
        ));
    }
    if !client.grants.iter().any(|g| g == kind) {
        return Err(Failure::bad(
            "unauthorized_client",
            "Client is not registered for this grant type",
        ));
    }
    let code = kind == "authorization_code";
    let (key, ticket) = if code {
        let verifier = read("code_verifier");
        if !valid(read("code"), "mcp_code_")
            || !(43..=128).contains(&verifier.len())
            || !verifier
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
        {
            return Err(invalid("Invalid authorization code or verifier"));
        }
        let key = hash(read("code"));
        let row=sqlx::query_as::<_,Ticket>("SELECT grant_id,expires_at_us,consumed_at_us AS used_at_us,redirect_uri,code_challenge FROM mcp_oauth_codes WHERE code_hash=?")
            .bind(&key).fetch_optional(&mut *tx).await?.ok_or_else(||invalid("Invalid authorization code"))?;
        if row.redirect_uri != read("redirect_uri")
            || resource != read("resource")
            || !bool::from(
                digest(verifier)
                    .as_bytes()
                    .ct_eq(row.code_challenge.as_bytes()),
            )
        {
            return Err(invalid(
                "Authorization code binding or PKCE verification failed",
            ));
        }
        (key, row)
    } else {
        if !valid(read("refresh_token"), "mcp_rt_") {
            return Err(invalid("Invalid refresh token"));
        }
        let key = hash(read("refresh_token"));
        let row=sqlx::query_as::<_,Ticket>("SELECT grant_id,expires_at_us,used_at_us,'' AS redirect_uri,'' AS code_challenge FROM mcp_oauth_credentials WHERE key_hash=? AND kind='refresh'")
            .bind(&key).fetch_optional(&mut *tx).await?.ok_or_else(||invalid("Invalid refresh token"))?;
        (key, row)
    };
    let grant=sqlx::query_as::<_,Grant>("SELECT g.client_id,g.resource,g.expires_at_us,g.revoked_at_us,g.scope,g.token_version,u.email,u.password_hash,u.token_version AS version,u.role,u.status='active' AND u.deleted_at IS NULL AS active FROM mcp_oauth_grants g JOIN users u ON u.id=g.user_id WHERE g.id=?")
        .bind(&ticket.grant_id).fetch_optional(&mut *tx).await?.ok_or_else(||invalid(INVALID))?;
    if grant.client_id != read("client_id")
        || grant.resource != resource
        || !read("resource").is_empty() && read("resource") != grant.resource
    {
        return Err(invalid(if code {
            "Authorization code binding or PKCE verification failed"
        } else {
            "Token is not bound to this client and resource"
        }));
    }
    let now = now_us();
    if !grant.active
        || grant.revoked_at_us.is_some()
        || grant.expires_at_us <= now
        || grant.scope == "admin" && grant.role != "admin"
        || grant.token_version != fingerprint(&grant.email, &grant.password_hash, grant.version)
    {
        return Err(invalid(INVALID));
    }
    let expired = || invalid("Code or refresh token was expired, revoked, or already used");
    if ticket.used_at_us.is_some() {
        sqlx::query("UPDATE mcp_oauth_grants SET revoked_at_us=? WHERE id=?")
            .bind(now)
            .bind(&ticket.grant_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Err(expired());
    }
    if ticket.expires_at_us <= now {
        return Err(expired());
    }
    let mark = if code {
        "UPDATE mcp_oauth_codes SET consumed_at_us=? WHERE code_hash=?"
    } else {
        "UPDATE mcp_oauth_credentials SET used_at_us=? WHERE key_hash=?"
    };
    sqlx::query(mark)
        .bind(now)
        .bind(key)
        .execute(&mut *tx)
        .await?;
    let expiry = grant.expires_at_us.min(now + 600_000_000);
    let mut result = json!({"access_token":issue(&mut tx,&ticket.grant_id,"access",expiry).await?,"token_type":"Bearer","expires_in":(expiry-now)/1_000_000,"scope":"mcp"});
    if client.grants.iter().any(|g| g == "refresh_token") {
        result["refresh_token"] = issue(&mut tx, &ticket.grant_id, "refresh", grant.expires_at_us)
            .await?
            .into();
    }
    tx.commit().await?;
    Ok(Json(result))
}
pub(super) async fn revoke(
    State(store): State<Store>,
    h: HeaderMap,
    body: Body,
) -> Result<StatusCode, Failure> {
    let f = form(&h, body, "Only public clients are supported").await?;
    revoke_token(&store, get_param(&f, "token"), get_param(&f, "client_id")).await?;
    Ok(StatusCode::OK)
}
async fn revoke_token(store: &Store, token: &str, client_id: &str) -> Result<(), Failure> {
    if valid(token, "mcp_at_") || valid(token, "mcp_rt_") {
        sqlx::query("UPDATE mcp_oauth_grants SET revoked_at_us=? WHERE client_id=? AND revoked_at_us IS NULL AND id=(SELECT grant_id FROM mcp_oauth_credentials WHERE key_hash=?)")
            .bind(now_us()).bind(client_id).bind(hash(token)).execute(&store.0).await?;
    }
    Ok(())
}
