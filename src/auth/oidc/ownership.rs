use super::provider::Profile;
use crate::auth::Error;
use crate::{
    Store,
    auth::connect_identity::{ConnectMatch, IdentityClaims, Provider},
};

use sqlx::SqliteConnection;

impl Store {
    pub(in crate::auth) async fn oidc_identity(
        &self,
        db: &mut SqliteConnection,
        p: &Profile,
    ) -> Result<Option<ConnectMatch>, Error> {
        self.connect_owner(db, Provider::Oidc, &p.issuer, &p.subject)
            .await
    }

    pub(in crate::auth) async fn save_oidc_identity(
        &self,
        db: &mut SqliteConnection,
        p: &Profile,
        existing: Option<&ConnectMatch>,
        id: &str,
        name: Option<&str>,
        avatar: Option<&str>,
    ) -> Result<(), Error> {
        let metadata = serde_json::to_value(p).map_err(|_| Error::Unavailable)?;
        self.save_connect_owner(
            db,
            IdentityClaims {
                provider: Provider::Oidc,
                key: &p.issuer,
                subject: &p.subject,
                metadata,
            },
            existing,
            id,
            name,
            avatar,
        )
        .await
    }
}
