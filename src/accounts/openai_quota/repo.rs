use super::*;
use crate::settings::ScopedKeyPolicy;
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    platform: String,
    kind: String,
    parent: Option<String>,
    proxy_id: Option<String>,
    groups_json: String,
    rate_limited: bool,
    envelope: Vec<u8>,
    credential_tag: Vec<u8>,
}
impl Row {
    async fn load(db: &mut SqliteConnection, id: &str) -> super::super::Result<Option<Self>> {
        Ok(sqlx::query_as("SELECT a.id,a.platform,a.account_type AS kind,a.parent_account_id AS parent,a.proxy_id,d.envelope,d.credential_tag,coalesce(d.rate_limit_reset_at,0)>unixepoch() AS rate_limited,
            (SELECT json_group_array(group_id) FROM upstream_account_groups WHERE account_id=a.id) AS groups_json
            FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL")
            .bind(id).fetch_optional(db).await?)
    }
    fn permits(
        &self,
        policy: Option<&ScopedKeyPolicy>,
        action: &str,
    ) -> super::super::Result<bool> {
        let Some(policy) = policy else {
            return Ok(true);
        };
        let groups: Vec<String> =
            serde_json::from_str(&self.groups_json).map_err(|_| Error::Storage)?;
        Ok(policy.allows_account(action, &self.platform, &self.kind, &groups))
    }
}

pub(super) struct Source {
    pub owner_id: String,
    pub owner_tag: Vec<u8>,
    row_tag: Vec<u8>,
    pub owner_fields: PrivateFields,
    pub proxy: Option<proxies::ForwardProxy>,
    pub show_identity: bool,
    pub scope: Option<ScopedKeyPolicy>,
    pub can_read_quota: bool,
    pub can_read_referrals: bool,
    pub row_extra: Option<Object>,
    pub rate_limited: bool,
}

impl Source {
    // Internal scheduler only. Do not grant any administrator display permissions.
    pub(super) async fn active_parent(
        store: &Store,
        db: &mut SqliteConnection,
        id: &str,
    ) -> super::super::Result<Self> {
        let row = Row::load(db, id).await?.ok_or(CHANGED)?;
        if row.platform!="openai" || row.kind!="oauth" || row.parent.is_some() || !sqlx::query_scalar::<_,bool>("SELECT status='active' AND schedulable AND fingerprint_cooldown_until_us IS NULL AND (auto_pause=0 OR expires_at IS NULL OR expires_at>unixepoch()) FROM upstream_account_data WHERE account_id=?").bind(id).fetch_one(&mut *db).await? {return Err(CHANGED)}
        let owner_fields = crypto::open(&store.1, id, &row.envelope)?;
        if owner_fields.extra.as_ref().is_some_and(|extra| {
            !super::super::scheduling_threshold::trusted(&owner_fields.credentials, extra)
        }) {
            return Err(CHANGED);
        }
        let proxy = match row.proxy_id {
            Some(proxy) => Some(
                proxies::ForwardProxy::load(db, &store.1, &proxy)
                    .await
                    .map_err(|_| FAILED)?,
            ),
            None => None,
        };
        Ok(Self {
            owner_id: row.id,
            owner_tag: row.credential_tag.clone(),
            row_tag: row.credential_tag,
            row_extra: owner_fields.extra.clone(),
            owner_fields,
            proxy,
            show_identity: false,
            scope: None,
            can_read_quota: false,
            can_read_referrals: false,
            rate_limited: row.rate_limited,
        })
    }

    pub(super) async fn load(
        store: &Store,
        db: &mut SqliteConnection,
        actor: &AdminCredential,
        id: &str,
        operation: Operation,
    ) -> WebResult<Self> {
        let (action, restricted) = match operation {
            Operation::Card => (
                "openai.quota.read",
                super::super::openai_oauth::authorized(
                    db,
                    actor,
                    ScopedPermission::OpenAIQuotaRead,
                )
                .await?,
            ),
            Operation::Reset => (
                "openai.quota.reset",
                super::super::openai_oauth::authorized(
                    db,
                    actor,
                    ScopedPermission::OpenAIQuotaReset,
                )
                .await?,
            ),
            Operation::ReferralRead | Operation::ReferralInvite => {
                let (action, permission) = if matches!(operation, Operation::ReferralRead) {
                    (
                        "openai.referrals.read",
                        ScopedPermission::OpenAIReferralRead,
                    )
                } else {
                    (
                        "openai.referrals.invite",
                        ScopedPermission::OpenAIReferralInvite,
                    )
                };
                (
                    action,
                    super::super::openai_oauth::authorized(db, actor, permission).await?,
                )
            }
            Operation::Windows => (
                "accounts.usage.read",
                actor
                    .access_on(db, ScopedPermission::AccountUsageRead)
                    .await?
                    .1
                    .restricted,
            ),
        };
        let scope = match actor {
            AdminCredential::Key(key) if restricted => Some(key.verified_policy(db).await?.1),
            _ => None,
        };
        let policy = scope.as_ref();
        let hidden = || {
            Error::ProxyFailure(
                StatusCode::NOT_FOUND,
                "SCOPED_ACCOUNT_NOT_FOUND",
                "账户不存在",
            )
        };
        let row = Row::load(db, id).await?.ok_or_else(|| {
            if restricted {
                hidden()
            } else if matches!(
                operation,
                Operation::ReferralRead | Operation::ReferralInvite
            ) {
                Error::AccountNotFound
            } else {
                Error::ProxyFailure(
                    StatusCode::NOT_FOUND,
                    "OPENAI_QUOTA_ACCOUNT_NOT_FOUND",
                    "account not found",
                )
            }
        })?;
        if !row.permits(policy, action)? {
            return Err(hidden().into());
        }
        if matches!(
            operation,
            Operation::ReferralRead | Operation::ReferralInvite
        ) {
            if row.platform != "openai" || row.kind != "oauth" {
                return Err(Error::ProxyFailure(
                    StatusCode::BAD_REQUEST,
                    "OPENAI_REFERRAL_INVALID_ACCOUNT",
                    "referrals require an OpenAI OAuth account",
                )
                .into());
            }
            if matches!(operation, Operation::ReferralInvite) && row.parent.is_some() {
                return Err(Error::ProxyFailure(
                    StatusCode::CONFLICT,
                    "OPENAI_REFERRAL_SHADOW_ACCOUNT",
                    "send invitations from the parent account",
                )
                .into());
            }
        }
        if matches!(operation, Operation::Reset) && row.parent.is_some() {
            return Err(Error::ProxyFailure(
                StatusCode::CONFLICT,
                "SPARK_SHADOW_RESET_NOT_SUPPORTED",
                "spark shadow account does not support credit reset; reset the parent account",
            )
            .into());
        }
        let parent = if let Some(id) = &row.parent {
            Row::load(db, id).await?
        } else {
            None
        };
        let owner = parent.as_ref().unwrap_or(&row);
        if !owner.permits(policy, action)?
            || restricted && row.parent.is_some() && (parent.is_none() || owner.parent.is_some())
        {
            return Err(hidden().into());
        }
        if row.platform != "openai" {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "OPENAI_QUOTA_INVALID_PLATFORM",
                "account is not an OpenAI account",
            )
            .into());
        }
        if row.kind != "oauth" {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "OPENAI_QUOTA_INVALID_TYPE",
                "account is not an OAuth account",
            )
            .into());
        }
        if row.parent.is_some()
            && (parent.is_none()
                || owner.parent.is_some()
                || owner.platform != "openai"
                || owner.kind != "oauth")
        {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_GATEWAY,
                "OPENAI_QUOTA_SHADOW_RESOLVE_FAILED",
                "failed to resolve shadow account",
            )
            .into());
        }
        let owner_fields = crypto::open(&store.1, &owner.id, &owner.envelope)?;
        let row_extra = if parent.is_some() {
            crypto::open(&store.1, id, &row.envelope)?.extra
        } else {
            owner_fields.extra.clone()
        };
        let proxy = match &owner.proxy_id {
            Some(id) => Some(proxies::ForwardProxy::load(db, &store.1, id).await?),
            None => None,
        };
        Ok(Self {
            rate_limited: row.rate_limited,
            show_identity: row.permits(policy, "accounts.identity.read")?
                && owner.permits(policy, "accounts.identity.read")?,
            can_read_referrals: row.permits(policy, "openai.referrals.read")?
                && owner.permits(policy, "openai.referrals.read")?,
            can_read_quota: row.permits(policy, "openai.quota.read")?
                && owner.permits(policy, "openai.quota.read")?,
            scope,
            proxy,
            owner_id: owner.id.clone(),
            owner_tag: owner.credential_tag.clone(),
            row_tag: row.credential_tag,
            owner_fields,
            row_extra,
        })
    }
    pub(super) fn same_source(&self, other: &Self) -> bool {
        fn proxy(s: &Source) -> Option<(&str, &[u8])> {
            s.proxy.as_ref().map(|p| (p.id.as_str(), p.tag.as_slice()))
        }
        self.owner_id == other.owner_id
            && self.owner_tag == other.owner_tag
            && self.row_tag == other.row_tag
            && proxy(self) == proxy(other)
    }
    pub(super) fn can_replace(&self, old: &Self, key: &str) -> bool {
        self.row_extra.as_ref().and_then(|e| e.get(key))
            == old.row_extra.as_ref().and_then(|e| e.get(key))
    }
}

pub(in crate::accounts) async fn save(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    updates: Object,
) -> super::super::Result<()> {
    let row = Row::load(db, id).await?.ok_or(Error::AccountNotFound)?;
    let mut fields = crypto::open(&store.1, id, &row.envelope)?;
    fields.extra.get_or_insert_with(Object::new).extend(updates);
    let updated:String=sqlx::query_scalar("UPDATE upstream_account_data SET envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=? RETURNING updated_at")
        .bind(crypto::seal(&store.1,id,&fields)?).bind(id).fetch_one(&mut *db).await?;
    super::super::weekly::save(db, id, fields.extra.as_ref(), &updated).await?;
    super::super::record_change(db, id).await
}
