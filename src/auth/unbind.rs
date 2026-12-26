use super::{Auth, Error, Store, success};
use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde_json::Value;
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
        if provider != "google" {
            return Err(Error::IdentityProviderInvalid);
        }
        if super::binding::google_account(&mut tx, &user.id)
            .await?
            .is_some()
        {
            if !super::binding::can_remove(&user) {
                return Err(Error::IdentityUnbindLastMethod);
            }
            sqlx::query("DELETE FROM email_oauth_identities WHERE user_id=? AND provider_type='google' AND provider_key='google'")
                .bind(&user.id).execute(&mut *tx).await?;
            Self::revoke_sessions_on(&mut tx, claims).await?;
        }
        let profile = self.owner_profile(&mut tx, &user).await?;
        tx.commit().await?;
        Ok(profile)
    }
}
