use super::*;
use crate::auth::{self, Claims, Identity};
use axum::{
    Extension,
    extract::{RawQuery, State},
};
use serde::Deserialize;
use sqlx::SqliteConnection;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Authorization {
    response_type: String,
    client_id: String,
    redirect_uri: String,
    scope: String,
    state: String,
    code_challenge: String,
    code_challenge_method: String,
    resource: String,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Decision {
    authorization: Authorization,
    approved: bool,
    scope: String,
    read_only: Option<bool>,
}

impl Authorization {
    fn from_query(mut query: Params) -> Self {
        let mut field = |k: &str| query.remove(k).unwrap_or_default();
        Self {
            response_type: field("response_type"),
            client_id: field("client_id"),
            redirect_uri: field("redirect_uri"),
            scope: field("scope"),
            state: field("state"),
            code_challenge: field("code_challenge"),
            code_challenge_method: field("code_challenge_method"),
            resource: field("resource"),
        }
    }
    async fn validate(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        resource: &str,
    ) -> Result<client::Client, Failure> {
        let client = client::verify(store, db, &self.client_id).await?;
        if !client.redirects.contains(&digest(&self.redirect_uri)) {
            return Err(Failure::bad(
                "invalid_request",
                "redirect_uri must exactly match a registered URI",
            ));
        }
        if self.response_type != "code" {
            return Err(Failure::bad(
                "unsupported_response_type",
                "Only response_type=code is supported",
            ));
        }
        if !valid_scope(&self.scope) {
            return Err(Failure::bad(
                "invalid_scope",
                "Only the mcp OAuth scope is supported",
            ));
        }
        if self.resource != resource {
            return Err(Failure::bad(
                "invalid_target",
                "resource must identify this MCP endpoint",
            ));
        }
        if self.code_challenge_method != "S256"
            || !B64
                .decode(&self.code_challenge)
                .is_ok_and(|v| v.len() == 32 && B64.encode(v) == self.code_challenge)
        {
            return Err(Failure::bad(
                "invalid_request",
                "A valid S256 PKCE code challenge is required",
            ));
        }
        if self.state.len() > 2048 {
            return Err(Failure::bad("invalid_request", "state is too long"));
        }
        Ok(client)
    }
    fn redirect(&self, key: &str, value: &str) -> String {
        let (base, raw) = self
            .redirect_uri
            .split_once('?')
            .unwrap_or((&self.redirect_uri, ""));
        let mut query = BTreeMap::<String, Vec<String>>::new();
        for (key, value) in form_urlencoded::parse(raw.as_bytes()) {
            if !matches!(
                key.as_ref(),
                "code" | "error" | "error_description" | "state"
            ) {
                query
                    .entry(key.into_owned())
                    .or_default()
                    .push(value.into_owned());
            }
        }
        if !self.state.is_empty() {
            query.insert("state".into(), vec![self.state.clone()]);
        }
        query.insert(key.into(), vec![value.into()]);
        let mut form = form_urlencoded::Serializer::new(String::new());
        for (key, values) in query {
            for v in values {
                form.append_pair(&key, &v);
            }
        }
        format!("{base}?{}", form.finish())
    }
}

async fn owner(db: &mut SqliteConnection, claims: &Claims) -> Result<Identity, auth::Error> {
    let user = Store::access_on(db, claims).await?;
    if auth::backend_restricts(db, &user.role).await? {
        return Err(auth::Error::BackendSelfService);
    }
    Ok(user)
}
pub(super) async fn preview(
    State(store): State<Store>,
    resource: Option<Extension<crate::McpResource>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Result<Response, auth::Error> {
    let mut tx = store.0.begin().await?;
    owner(&mut tx, &store.claims(&headers)?).await?;
    let Some(Extension(resource)) = resource else {
        return Ok(Failure::disabled().panel());
    };
    let query = match params(query.as_deref().unwrap_or_default().as_bytes()) {
        Ok(p) => p,
        Err(e) => return Ok(e.panel()),
    };
    let a = Authorization::from_query(query);
    let client = match a.validate(&store, &mut tx, resource.url()).await {
        Ok(c) => c,
        Err(e) => return Ok(e.panel()),
    };
    Ok(auth::success(json!({"client_id":a.client_id,"client_name":client.name,"redirect_uri":a.redirect_uri,"resource":a.resource,"scope":"mcp"})).into_response())
}

fn panel_error(status: StatusCode, reason: &str, message: &str) -> Response {
    let mut body = json!({"code":status.as_u16(),"message":message});
    if !reason.is_empty() {
        body["reason"] = reason.into();
    }
    (status, Json(body)).into_response()
}
pub(super) async fn decide(
    State(store): State<Store>,
    resource: Option<Extension<crate::McpResource>>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, auth::Error> {
    let claims = store.claims(&headers)?;
    store.session_identity(&claims).await?;
    let Some(Extension(resource)) = resource else {
        return Ok(Failure::disabled().panel());
    };
    let Some(input) = read_json::<Decision>(&headers, body, 16384).await else {
        return Ok(panel_error(
            StatusCode::BAD_REQUEST,
            "",
            "Invalid OAuth authorization request",
        ));
    };
    apply_decision(&store, &claims, input, resource.url()).await
}

async fn apply_decision(
    store: &Store,
    claims: &Claims,
    input: Decision,
    resource: &str,
) -> Result<Response, auth::Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let user = owner(&mut tx, claims).await?;
    let read_only = input.read_only.unwrap_or(true);
    if input.approved && input.scope == "admin" {
        if user.role != "admin" {
            return Ok(panel_error(
                StatusCode::FORBIDDEN,
                "",
                "Only administrators can authorize admin MCP access",
            ));
        }
        let (enabled,verified):(bool,bool)=sqlx::query_as("SELECT p.step_up_enabled,coalesce(s.step_up_until>unixepoch(),0) FROM panel_settings p CROSS JOIN auth_sessions s WHERE p.singleton=1 AND s.sid=? AND s.user_id=?").bind(&claims.sid).bind(&user.id).fetch_one(&mut *tx).await?;
        if (enabled || !read_only) && (!user.totp_enabled || !verified) {
            return Ok(crate::settings::step_up_failure(user.totp_enabled));
        }
    }
    let a = input.authorization;
    let client = match a.validate(store, &mut tx, resource).await {
        Ok(c) => c,
        Err(e) => return Ok(e.panel()),
    };
    let now = now_us();
    let redirect = if input.approved {
        let scope = if input.scope.is_empty() {
            "user"
        } else {
            &input.scope
        };
        if !matches!(scope, "user" | "admin") {
            return Ok(Failure::bad(
                "invalid_scope",
                "Management permission must be user or admin",
            )
            .panel());
        }
        let active:i64=sqlx::query_scalar("SELECT count(*) FROM mcp_oauth_grants WHERE user_id=? AND revoked_at_us IS NULL AND expires_at_us>?").bind(&user.id).bind(now).fetch_one(&mut *tx).await?;
        if active >= 20 {
            return Ok(panel_error(
                StatusCode::CONFLICT,
                "MCP_GRANT_LIMIT",
                "Revoke an existing MCP authorization before authorizing another client (maximum 20 active authorizations)",
            ));
        }
        sqlx::query("DELETE FROM mcp_oauth_grants WHERE id IN (SELECT id FROM mcp_oauth_grants WHERE expires_at_us<? ORDER BY expires_at_us LIMIT 100)").bind(now-7*86_400_000_000).execute(&mut *tx).await?;
        let grant = random::<32>().map_err(|_| auth::Error::Unavailable)?;
        let code = format!(
            "mcp_code_{}",
            random::<32>().map_err(|_| auth::Error::Unavailable)?
        );
        sqlx::query("INSERT INTO mcp_oauth_grants(id,client_id,client_name,user_id,token_version,resource,scope,read_only,created_at_us,expires_at_us) VALUES(?,?,?,?,?,?,?,?,?,?)")
            .bind(&grant).bind(&a.client_id).bind(client.name).bind(&user.id).bind(fingerprint(&user.email,&user.password_hash,user.token_version))
            .bind(&a.resource).bind(scope).bind(read_only).bind(now).bind(now+30*86_400_000_000).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO mcp_oauth_codes(code_hash,grant_id,redirect_uri,code_challenge,expires_at_us) VALUES(?,?,?,?,?)")
            .bind(token::hash(&code)).bind(grant).bind(&a.redirect_uri).bind(&a.code_challenge).bind(now+300_000_000).execute(&mut *tx).await?;
        a.redirect("code", &code)
    } else {
        a.redirect("error", "access_denied")
    };
    sqlx::query("INSERT INTO audit_logs(id,created_us,actor_user_id,actor_email,actor_role,auth_method,action,method,path,status_code) VALUES(?,?,?,?,?,'jwt','user.mcp.authorize','POST','/api/v1/user/mcp/authorize',200)")
        .bind(uuid::Uuid::now_v7().to_string()).bind(now).bind(&user.id).bind(&user.email).bind(&user.role).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(auth::success(json!({"redirect_url":redirect})).into_response())
}
