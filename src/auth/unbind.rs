use super::{Auth, Error, Identity, Store, success};
use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(super) async fn another_method(
    db: &mut SqliteConnection,
    user: &Identity,
    provider: &str,
) -> Result<bool, Error> {
    let ordinary = crate::user_directory::bindable(&crate::user_directory::normalized(&user.email));
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM profile_identity_sources WHERE user_id=?1
                AND provider IN ('oidc','wechat','dingtalk') AND provider<>?2)
         OR (?3 AND (EXISTS(SELECT 1 FROM users WHERE id=?1 AND lower(trim(coalesce(signup_source,''))) IN ('','email'))
             OR EXISTS(SELECT 1 FROM email_login_identities WHERE user_id=?1
                       AND source IN ('auth_service_dual_write','auth_service_login_backfill','auth_service_email_bind'))
             OR EXISTS(SELECT 1 FROM profile_email_binding_evidence JOIN profile_email_identities USING(identity_id)
                       WHERE user_id=?1 AND login_identity=0)))")
        .bind(&user.id).bind(provider).bind(ordinary).fetch_one(db).await?)
}

pub(super) async fn handle(
    State(auth): State<Auth>,
    headers: HeaderMap,
    Path(provider): Path<String>,
) -> Result<Json<Value>, Error> {
    let claims = auth.store.claims(&headers)?;
    let provider = provider.trim().to_ascii_lowercase();
    let profile = auth.store.unbind_provider(&claims, &provider).await?;
    Ok(success(profile))
}

pub(super) async fn email(state: State<Auth>, headers: HeaderMap) -> Result<Json<Value>, Error> {
    handle(state, headers, Path("email".to_owned())).await
}

impl Store {
    async fn unbind_provider(
        &self,
        claims: &super::Claims,
        provider: &str,
    ) -> Result<Value, Error> {
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let user = Self::access_on(&mut tx, claims).await?;
        if super::backend_restricts(&mut tx, &user.role).await? {
            return Err(Error::BackendSelfService);
        }
        if !matches!(provider, "oidc" | "wechat" | "dingtalk") {
            return Err(Error::IdentityProviderInvalid);
        }
        let bound: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM profile_identity_sources WHERE user_id=? AND provider=?)",
        )
        .bind(&user.id)
        .bind(provider)
        .fetch_one(&mut *tx)
        .await?;
        if bound {
            if !another_method(&mut tx, &user, provider).await? {
                return Err(Error::IdentityUnbindLastMethod);
            }
            sqlx::query("DELETE FROM profile_identity_sources WHERE user_id=? AND provider=?")
                .bind(&user.id)
                .bind(provider)
                .execute(&mut *tx)
                .await?;
            Self::revoke_sessions_on(&mut tx, claims).await?;
        }
        let profile = self.owner_profile(&mut tx, &user).await?;
        tx.commit().await?;
        Ok(profile)
    }
}
