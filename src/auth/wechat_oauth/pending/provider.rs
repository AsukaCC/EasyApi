use super::super::{callback::Profile as Wechat, ownership::Matches};
use crate::{
    Store,
    auth::{
        Error,
        connect_identity::{ConnectMatch, IdentityClaims, Provider},
        dingtalk::Profile as Dingtalk,
        oidc::provider::Profile as Oidc,
    },
};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

// The untagged WeChat representation preserves envelopes already stored before OIDC support.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(in crate::auth) enum ProviderProfile {
    Wechat(Wechat),
    Oidc(Oidc),
    Dingtalk(Dingtalk),
}

pub(super) enum Owners {
    Wechat(Matches),
    Connect(Option<ConnectMatch>),
}

impl Owners {
    pub(super) fn owner(&self) -> Result<Option<&str>, Error> {
        match self {
            Self::Wechat(m) => m.owner(),
            Self::Connect(Some(m)) if !m.active => Err(Error::Inactive),
            Self::Connect(m) => Ok(m.as_ref().map(|v| v.owner.as_str())),
        }
    }
    pub(super) fn check_target(&self, id: &str) -> Result<(), Error> {
        match self {
            Self::Wechat(m) => m.check_target(id),
            Self::Connect(Some(m)) if m.owner != id => Err(Error::IdentityOwnerConflict),
            Self::Connect(_) => Ok(()),
        }
    }
}

impl ProviderProfile {
    pub(super) fn provider(&self) -> &'static str {
        match self {
            Self::Wechat(_) => "wechat",
            Self::Oidc(_) => "oidc",
            Self::Dingtalk(_) => "dingtalk",
        }
    }
    pub(super) fn email(&self) -> &str {
        match self {
            Self::Wechat(p) => &p.email,
            Self::Oidc(p) => &p.email,
            Self::Dingtalk(p) => &p.resolved_email,
        }
    }
    pub(super) fn username(&self) -> &str {
        match self {
            Self::Wechat(p) => &p.username,
            Self::Oidc(p) => &p.username,
            Self::Dingtalk(p) => {
                if p.username.is_empty() {
                    p.resolved_email.split('@').next().unwrap_or_default()
                } else {
                    &p.username
                }
            }
        }
    }
    pub(super) fn subject(&self) -> &str {
        match self {
            Self::Wechat(p) => &p.subject,
            Self::Oidc(p) => &p.subject,
            Self::Dingtalk(p) => &p.subject,
        }
    }
    pub(super) fn display(&self) -> &str {
        match self {
            Self::Wechat(p) => &p.suggested_display_name,
            Self::Oidc(p) => &p.suggested_display_name,
            Self::Dingtalk(_) => "",
        }
    }
    pub(super) fn avatar(&self) -> &str {
        match self {
            Self::Wechat(p) => &p.suggested_avatar_url,
            Self::Oidc(p) => &p.suggested_avatar_url,
            Self::Dingtalk(_) => "",
        }
    }
    pub(super) async fn matches(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
    ) -> Result<Owners, Error> {
        match self {
            Self::Wechat(p) => Ok(Owners::Wechat(store.wechat_matches(db, p).await?)),
            Self::Dingtalk(p) => Ok(Owners::Connect(
                store
                    .connect_owner(db, Provider::Dingtalk, "dingtalk", &p.subject)
                    .await?,
            )),
            Self::Oidc(p) => Ok(Owners::Connect(store.oidc_identity(db, p).await?)),
        }
    }
    pub(super) async fn write(
        &self,
        store: &Store,
        db: &mut SqliteConnection,
        owners: &Owners,
        id: &str,
        name: Option<&str>,
        avatar: Option<&str>,
    ) -> Result<(), Error> {
        owners.check_target(id)?;
        match (self, owners) {
            (Self::Wechat(p), Owners::Wechat(m)) => {
                store
                    .repair_wechat_identity(db, p, m, id, name, avatar)
                    .await
            }
            (Self::Oidc(p), Owners::Connect(m)) => {
                store
                    .save_oidc_identity(db, p, m.as_ref(), id, name, avatar)
                    .await
            }
            (Self::Dingtalk(p), Owners::Connect(m)) => {
                let metadata = serde_json::json!({"email":p.email,"username":p.username,"nickname":p.nickname,"subject":p.subject,
                    "corp_user_id":p.corp_user_id,"union_id":p.subject,"corp_id":p.corp_id,"primary_dept_id":p.primary_dept_id});
                store
                    .save_connect_owner(
                        db,
                        IdentityClaims {
                            provider: Provider::Dingtalk,
                            key: "dingtalk",
                            subject: &p.subject,
                            metadata,
                        },
                        m.as_ref(),
                        id,
                        name,
                        avatar,
                    )
                    .await
            }
            _ => Err(Error::Unavailable),
        }
    }
}
