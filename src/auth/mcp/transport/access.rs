use super::super::{fingerprint, now_us, token};
use crate::{
    Store,
    auth::{Claims, Error, repo::Identity},
};
use sqlx::SqliteConnection;

#[derive(Clone, sqlx::FromRow)]
pub(crate) struct Principal {
    pub(super) grant_id: String,
    pub(super) owner: String,
    pub(super) role: String,
    pub(super) scope: String,
    pub(super) read_only: bool,
    resource: String,
    key_hash: String,
    pub(super) email: String,
    version: i64,
    last_used_at_us: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct Authorized {
    #[sqlx(flatten)]
    principal: Principal,
    #[sqlx(flatten)]
    identity: Identity,
    grant_version: i64,
}

impl Principal {
    pub(super) fn claims(&self) -> Claims {
        Claims {
            user_id: self.owner.clone(),
            email: self.email.clone(),
            role: self.role.clone(),
            sid: format!("mcp:{}", self.grant_id),
            token_version: self.version,
            iat: 0,
            exp: 0,
            nbf: 0,
            bnd: None,
        }
    }
    async fn load(
        db: &mut SqliteConnection,
        key: &str,
        resource: &str,
        now: i64,
    ) -> Result<Option<Authorized>, sqlx::Error> {
        let row = sqlx::query_as::<_, Authorized>(
            "SELECT u.*, g.id AS grant_id, g.user_id AS owner, g.scope, g.read_only, g.resource,
             c.key_hash, u.token_version AS version, g.last_used_at_us, g.token_version AS grant_version
             FROM mcp_oauth_credentials c JOIN mcp_oauth_grants g ON g.id=c.grant_id JOIN users u ON u.id=g.user_id
             WHERE c.key_hash=?1 AND c.kind='access' AND c.expires_at_us>?2 AND g.expires_at_us>?2
             AND g.revoked_at_us IS NULL AND g.resource=?3 AND u.deleted_at IS NULL AND u.status='active'
             AND (g.scope='user' OR (g.scope='admin' AND u.role='admin'))"
        ).bind(key).bind(now).bind(resource).fetch_optional(db).await?;
        Ok(row.filter(|r| {
            r.grant_version
                == fingerprint(
                    &r.identity.email,
                    &r.identity.password_hash,
                    r.identity.token_version,
                )
        }))
    }
    pub(super) async fn authenticate(
        store: &Store,
        raw: &str,
        resource: &str,
    ) -> Result<Option<Self>, sqlx::Error> {
        if !token::valid(raw, "mcp_at_") {
            return Ok(None);
        }
        let key = token::hash(raw);
        let now = now_us();
        let mut db = store.0.acquire().await?;
        let Some(Authorized { principal: p, .. }) =
            Self::load(&mut db, &key, resource, now).await?
        else {
            return Ok(None);
        };
        if p.last_used_at_us
            .is_none_or(|last| last <= now - 60_000_000)
        {
            sqlx::query("UPDATE mcp_oauth_grants SET last_used_at_us=?1 WHERE id=?2 AND revoked_at_us IS NULL AND expires_at_us>?1
                AND (last_used_at_us IS NULL OR last_used_at_us<=?1-60000000)")
                .bind(now).bind(&p.grant_id).execute(&mut *db).await?;
        }
        Ok(Some(p))
    }
    pub(in crate::auth) async fn identity(
        &self,
        db: &mut SqliteConnection,
        claims: &Claims,
    ) -> Result<Identity, Error> {
        let Authorized {
            principal: current,
            identity,
            ..
        } = Self::load(db, &self.key_hash, &self.resource, now_us())
            .await?
            .ok_or(Error::AccessRevoked)?;
        if claims.sid != self.claims().sid
            || claims.user_id != current.owner
            || self.grant_id != current.grant_id
            || current.scope != self.scope
            || current.read_only != self.read_only
            || self.role != current.role
        {
            return Err(Error::AccessRevoked);
        }
        Ok(identity)
    }
}
