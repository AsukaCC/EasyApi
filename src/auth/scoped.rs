use super::{Admin, Error};
use crate::Store;
use axum::{
    extract::FromRequestParts,
    http::{Method, request::Parts},
};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::net::IpAddr;
use subtle::ConstantTimeEq;

#[derive(Clone, Copy)]
pub(crate) struct AdminReader {
    pub restricted: bool,
}
impl FromRequestParts<Store> for AdminReader {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, store: &Store) -> Result<Self, Error> {
        if let Some(reader) = parts.extensions.get::<Self>() {
            return Ok(*reader);
        }
        Admin::from_request_parts(parts, store).await?;
        Ok(Self { restricted: false })
    }
}

#[derive(sqlx::FromRow)]
struct Key {
    name: String,
    key_hash: String,
    allowed_ips: String,
    enabled: bool,
    expires_us: Option<i64>,
    revoked_us: Option<i64>,
    deleted_us: Option<i64>,
    policy: String,
    created_by: String,
}

fn allowed_ip(rules: &[String], peer: Option<IpAddr>) -> bool {
    if rules.is_empty() {
        return true;
    }
    let Some(ip) = peer.map(|p| p.to_canonical()) else {
        return false;
    };
    rules.iter().any(|s| {
        if let Ok(single) = s.parse::<IpAddr>() {
            return single.to_canonical() == ip;
        }
        s.parse::<ipnet::IpNet>()
            .is_ok_and(|net| crate::client_ip::contains(&net, ip))
    })
}

#[derive(Clone)]
pub(crate) struct KeyCredential {
    id: String,
    digest: String,
    peer: Option<IpAddr>,
}

impl KeyCredential {
    pub(crate) async fn verified_policy(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<(String, crate::settings::ScopedKeyPolicy), Error> {
        let (owner, policy) = self.verify(db).await?;
        if !active_creator(db, &owner).await? {
            return Err(Error::InvalidAdminKey);
        }
        Ok((
            owner,
            serde_json::from_str(&policy).map_err(|_| Error::InvalidAdminKey)?,
        ))
    }

    pub(crate) fn receipt_scope(
        &self,
        policy: &crate::settings::ScopedKeyPolicy,
    ) -> Result<String, Error> {
        receipt_actor_scope(&self.id, policy)
    }
    pub(crate) fn parse(raw: &str, peer: Option<IpAddr>) -> Result<Self, Error> {
        let (id, secret) = raw
            .strip_prefix("adm_sc_")
            .and_then(|s| s.split_once('_'))
            .ok_or(Error::InvalidAdminKey)?;
        if id.len() != 24 || secret.len() != 64 || secret.contains('_') {
            return Err(Error::InvalidAdminKey);
        }
        Ok(Self {
            id: id.to_owned(),
            digest: hex::encode(Sha256::digest(raw.as_bytes())),
            peer,
        })
    }
    pub(crate) async fn verify(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<(String, String), Error> {
        self.verify_for_request(db, None).await
    }
    pub(crate) async fn verify_for_request(
        &self,
        db: &mut SqliteConnection,
        audit: Option<&mut crate::audit::KeyRequest>,
    ) -> Result<(String, String), Error> {
        let row:Key=sqlx::query_as("SELECT name,key_hash,allowed_ips,enabled,expires_us,revoked_us,deleted_us,policy,created_by FROM scoped_admin_api_keys WHERE id=?")
        .bind(&self.id).fetch_optional(&mut *db).await?.ok_or(Error::InvalidAdminKey)?;
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        if !bool::from(self.digest.as_bytes().ct_eq(row.key_hash.as_bytes())) {
            return Err(Error::InvalidAdminKey);
        }
        if let Some(audit) = audit {
            let policy: crate::settings::ScopedKeyPolicy =
                serde_json::from_str(&row.policy).map_err(|_| Error::InvalidAdminKey)?;
            audit.identify(&row.created_by, &self.id, &row.name, policy.full_access);
        }
        if !row.enabled
            || row.revoked_us.is_some()
            || row.deleted_us.is_some()
            || row.expires_us.is_some_and(|end| end <= now)
        {
            return Err(Error::InvalidAdminKey);
        }
        let ips: Option<Vec<String>> =
            serde_json::from_str(&row.allowed_ips).map_err(|_| Error::InvalidAdminKey)?;
        if !allowed_ip(ips.as_deref().unwrap_or_default(), self.peer) {
            return Err(Error::InvalidAdminKey);
        }
        Ok((row.created_by, row.policy))
    }
    pub(crate) async fn record_use(&self, db: &mut SqliteConnection) -> Result<(), Error> {
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        sqlx::query("UPDATE scoped_admin_api_keys SET last_used_us=?,last_used_ip=? WHERE id=?")
            .bind(now)
            .bind(self.peer.map(|p| p.to_string()).unwrap_or_default())
            .bind(&self.id)
            .execute(&mut *db)
            .await?;
        Ok(())
    }
}

pub(crate) fn legacy_receipt_namespace(scope: &str, actor: &str) -> String {
    format!(
        "scoped-admin:{}",
        hex::encode(Sha256::digest(format!("{scope}\0{actor}")))
    )
}

pub(crate) fn receipt_actor_scope(
    id: &str,
    policy: &crate::settings::ScopedKeyPolicy,
) -> Result<String, Error> {
    let encoded = serde_json::to_vec(policy).map_err(|_| Error::InvalidAdminKey)?;
    Ok(format!(
        "admin-key:{id}:{}",
        hex::encode(Sha256::digest(encoded))
    ))
}

pub(crate) async fn active_creator(db: &mut SqliteConnection, owner: &str) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND role='admin' AND status='active' AND deleted_at IS NULL)").bind(owner).fetch_one(db).await?)
}

#[derive(Clone)]
pub(crate) enum AdminCredential {
    Unrestricted(super::AdminProof),
    Key(KeyCredential),
}

impl<S: Sync + Send> FromRequestParts<S> for AdminCredential
where
    Store: axum::extract::FromRef<S>,
{
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Error> {
        if let Some(key) = parts.extensions.get::<KeyCredential>() {
            return Ok(Self::Key(key.clone()));
        }
        <Store as axum::extract::FromRef<S>>::from_ref(state)
            .admin_claims(&parts.headers)
            .map(Self::Unrestricted)
    }
}

impl AdminCredential {
    pub(crate) async fn policy_on(
        &self,
        db: &mut SqliteConnection,
        permission: ScopedPermission,
    ) -> Result<(String, Option<crate::settings::ScopedKeyPolicy>), Error> {
        if let Self::Key(key) = self {
            let (owner, policy) = key.verified_policy(db).await?;
            permission.authorize_policy(&policy)?;
            return Ok((owner, (!policy.full_access).then_some(policy)));
        }
        Ok((self.actor_on(db, permission).await?, None))
    }

    pub(crate) async fn actor_on(
        &self,
        db: &mut SqliteConnection,
        permission: ScopedPermission,
    ) -> Result<String, Error> {
        Ok(self.access_on(db, permission).await?.0)
    }

    pub(crate) async fn access_on(
        &self,
        db: &mut SqliteConnection,
        permission: ScopedPermission,
    ) -> Result<(String, AdminReader), Error> {
        match self {
            Self::Unrestricted(claims) => Ok((
                Store::admin_on(db, claims).await?.id,
                AdminReader { restricted: false },
            )),
            Self::Key(key) => {
                let (owner, policy) = key.verified_policy(db).await?;
                Ok((owner, permission.authorize_policy(&policy)?))
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ScopedPermission {
    PaymentRead,
    PaymentCancel,
    PaymentFulfill,
    PaymentRefund,
    PaymentPlansRead,
    PaymentPlansWrite,
    SubscriptionAssign,
    SubscriptionExtend,
    SubscriptionReset,
    SubscriptionRestore,
    SubscriptionRevoke,
    SubscriptionRead,
    UsageRead,
    AccountRead,
    AccountDetail,
    AccountLoginRead,
    AccountStatus,
    AccountEdit,
    AccountCreate,
    AccountDelete,
    AccountRecover,
    AccountRefresh,
    AccountBulkEdit,
    FingerprintRead,
    FingerprintWrite,
    AccountUsageRead,
    OpenAIQuotaRead,
    OpenAIQuotaReset,
    OpenAIReferralRead,
    OpenAIReferralInvite,
    OpenAITokensRefresh,
    CodexSessionImport,
    UsersRead,
    BalanceRead,
    BalanceWrite,
    UserQuotasRead,
    UserQuotasWrite,
    ProxyRead,
    AnnouncementRead,
    AnnouncementWrite,
    AnnouncementDelete,
    ModelDefaultsRead,
    GroupModelCandidates,
    GroupModelsWrite,
    GroupDetail,
    GroupConfigRead,
    PromoRead,
    PromoWrite,
    PromoDelete,
    DashboardRead,
    SystemRead,
    OpsRead,
    OpsErrorsRead,
    OpsErrorsResolve,
    OpsAlertsRead,
    OpsAlertsWrite,
    FullAccess,
}
impl ScopedPermission {
    pub(crate) fn for_route(method: &Method, path: &str) -> Result<Self, Error> {
        if crate::settings::data_management::registered(method, path) {
            return Ok(Self::FullAccess);
        }
        match (method, path) {
            (&Method::GET, "/api/v1/admin/accounts" | "/api/v1/admin/accounts/{id}/models") => {
                Ok(Self::AccountRead)
            }
            (&Method::GET | &Method::PUT, "/api/v1/admin/accounts/{id}/grok-media-eligibility") => {
                Ok(Self::FullAccess)
            }
            (&Method::POST, "/api/v1/admin/accounts") => Ok(Self::AccountCreate),
            (&Method::POST, "/api/v1/admin/accounts/bulk-update") => Ok(Self::AccountBulkEdit),
            (&Method::POST, "/api/v1/admin/accounts/{id}/schedulable") => Ok(Self::AccountStatus),
            (&Method::GET, "/api/v1/admin/accounts/{id}/login-credentials") => {
                Ok(Self::AccountLoginRead)
            }
            (&Method::GET, "/api/v1/admin/accounts/{id}") => Ok(Self::AccountDetail),
            (&Method::DELETE, "/api/v1/admin/accounts/{id}") => Ok(Self::AccountDelete),
            (&Method::POST, "/api/v1/admin/accounts/{id}/refresh") => Ok(Self::AccountRefresh),
            (&Method::POST, "/api/v1/admin/accounts/{id}/clear-error") => Ok(Self::AccountRecover),
            (&Method::PUT, "/api/v1/admin/accounts/{id}") => Ok(Self::AccountEdit),
            (
                &Method::POST,
                "/api/v1/admin/accounts/models/sync-upstream-preview"
                | "/api/v1/admin/accounts/{id}/models/sync-upstream",
            )
            | (&Method::PUT, "/api/v1/admin/accounts/{id}/upstream-billing-probe") => {
                Ok(Self::FullAccess)
            }
            (
                &Method::GET,
                crate::accounts::protection::STRATEGIES | crate::accounts::protection::SET,
            ) => Ok(Self::FullAccess),
            (
                &Method::PUT,
                crate::accounts::protection::SET | crate::accounts::protection::INTEGRITY,
            )
            | (
                &Method::POST,
                crate::accounts::protection::APPLY
                | crate::accounts::protection::REVERT
                | crate::accounts::protection::BATCH,
            ) => Ok(Self::FullAccess),
            (&Method::GET | &Method::POST, crate::accounts::tls_profiles::COLLECTION)
            | (
                &Method::GET | &Method::PUT | &Method::DELETE,
                crate::accounts::tls_profiles::ITEM,
            ) => Ok(Self::FullAccess),
            (
                &Method::GET,
                "/api/v1/admin/proxies/data"
                | "/api/v1/admin/accounts/data"
                | "/api/v1/admin/usage/search-users"
                | "/api/v1/admin/usage/search-api-keys"
                | "/api/v1/admin/accounts/admin-usage"
                | "/api/v1/admin/accounts/admin-usage/stats"
                | "/api/v1/admin/accounts/admin-usage/trend"
                | "/api/v1/admin/accounts/admin-usage/groups"
                | "/api/v1/admin/accounts/admin-usage/models"
                | "/api/v1/admin/accounts/admin-usage/snapshot"
                | "/api/v1/admin/accounts/admin-usage/search-users"
                | "/api/v1/admin/accounts/admin-usage/search-api-keys"
                | "/api/v1/admin/groups/usage-summary"
                | "/api/v1/admin/groups/{id}/stats"
                | "/api/v1/admin/groups/{id}/dynamic-rate-usage"
                | "/api/v1/admin/groups/live-capability"
                | "/api/v1/admin/settings/codex-outbound-diagnostics",
            )
            | (&Method::POST, "/api/v1/admin/groups" | "/api/v1/admin/groups/{id}/duplicate")
            | (&Method::PUT, "/api/v1/admin/groups/sort-order")
            | (&Method::DELETE, "/api/v1/admin/groups/{id}") => Ok(Self::FullAccess),
            (
                &Method::POST,
                "/api/v1/admin/proxies/data"
                | "/api/v1/admin/accounts/data"
                | "/api/v1/admin/accounts/batch"
                | "/api/v1/admin/accounts/{id}/duplicate"
                | "/api/v1/admin/accounts/batch-delete"
                | "/api/v1/admin/accounts/{id}/test"
                | "/api/v1/admin/accounts/batch-clear-error"
                | "/api/v1/admin/accounts/data/preflight"
                | "/api/v1/admin/accounts/sync/crs/preview"
                | "/api/v1/admin/accounts/sync/crs"
                | crate::settings::system_updates::RESTART
                | crate::settings::system_updates::UPDATE
                | crate::settings::system_updates::ROLLBACK,
            ) => Ok(Self::FullAccess),
            (
                &Method::GET,
                crate::settings::system_updates::VERSION
                | crate::settings::system_updates::CHECK
                | crate::settings::system_updates::ROLLBACK_OPTIONS,
            ) => Ok(Self::SystemRead),
            (
                &Method::GET,
                "/api/v1/admin/dashboard/snapshot-v2"
                | "/api/v1/admin/dashboard/stats"
                | "/api/v1/admin/dashboard/realtime"
                | "/api/v1/admin/dashboard/trend"
                | "/api/v1/admin/dashboard/models"
                | "/api/v1/admin/dashboard/groups"
                | "/api/v1/admin/dashboard/users-trend"
                | "/api/v1/admin/dashboard/users-ranking"
                | "/api/v1/admin/dashboard/user-breakdown"
                | "/api/v1/admin/dashboard/api-keys-trend",
            )
            | (
                &Method::POST,
                "/api/v1/admin/dashboard/users-usage" | "/api/v1/admin/dashboard/api-keys-usage",
            ) => Ok(Self::DashboardRead),
            (
                &Method::GET,
                "/api/v1/admin/prompt-audit/runtime"
                | "/api/v1/admin/prompt-audit/events"
                | "/api/v1/admin/prompt-audit/events/{id}"
                | "/api/v1/admin/risk-control/logs"
                | "/api/v1/admin/risk-control/status",
            )
            | (
                &Method::DELETE,
                "/api/v1/admin/prompt-audit/events/{id}"
                | "/api/v1/admin/risk-control/hashes"
                | "/api/v1/admin/risk-control/hashes/all",
            )
            | (
                &Method::POST,
                "/api/v1/admin/risk-control/users/{user_id}/unban"
                | "/api/v1/admin/risk-control/api-keys/test"
                | "/api/v1/admin/prompt-audit/events/delete-preview"
                | "/api/v1/admin/prompt-audit/events/delete-by-filter"
                | "/api/v1/admin/prompt-audit/events/batch-delete"
                | "/api/v1/admin/prompt-audit/endpoints/probe"
                | "/api/v1/admin/settings/web-search-emulation/test"
                | "/api/v1/admin/settings/web-search-emulation/reset-usage",
            ) => Ok(Self::FullAccess),
            (
                &Method::GET,
                "/api/v1/admin/channel-monitor-v2/dimensions"
                | "/api/v1/admin/channel-monitor-v2/users"
                | "/api/v1/admin/channel-monitor-v2/snapshot"
                | "/api/v1/admin/channel-monitor-v2/models"
                | "/api/v1/admin/channel-monitor-v2/matrix"
                | "/api/v1/admin/channel-monitor-v2/errors",
            )
            | (
                &Method::GET | &Method::PUT,
                "/api/v1/admin/risk-control/config"
                | "/api/v1/admin/prompt-audit/config"
                | "/api/v1/admin/settings/web-search-emulation",
            )
            | (&Method::GET | &Method::PUT, "/api/v1/admin/channel-monitor-v2/config")
            | (
                &Method::GET,
                "/api/v1/admin/channels/pricing/sync-models"
                | "/api/v1/admin/channels/model-pricing",
            )
            | (&Method::GET | &Method::POST, "/api/v1/admin/channels")
            | (&Method::GET | &Method::PUT | &Method::DELETE, "/api/v1/admin/channels/{id}") => {
                Ok(Self::FullAccess)
            }
            (
                &Method::GET | &Method::PUT,
                "/api/v1/admin/ops/advanced-settings"
                | "/api/v1/admin/ops/runtime/alert"
                | "/api/v1/admin/ops/runtime/logging"
                | "/api/v1/admin/ops/email-notification/config"
                | "/api/v1/admin/ops/settings/metric-thresholds",
            ) => Ok(Self::FullAccess),
            (
                &Method::GET,
                "/api/v1/admin/ops/dashboard/overview"
                | "/api/v1/admin/ops/dashboard/openai-token-stats"
                | "/api/v1/admin/ops/dashboard/snapshot-v2"
                | "/api/v1/admin/ops/dashboard/throughput-trend"
                | "/api/v1/admin/ops/dashboard/error-trend"
                | "/api/v1/admin/ops/dashboard/error-distribution"
                | "/api/v1/admin/ops/dashboard/latency-histogram"
                | "/api/v1/admin/ops/auth-cache-invalidation/health"
                | "/api/v1/admin/ops/ingress-rejections"
                | "/api/v1/admin/ops/ingress-rejections/health"
                | "/api/v1/admin/ops/realtime-traffic"
                | "/api/v1/admin/ops/concurrency"
                | "/api/v1/admin/ops/user-concurrency"
                | "/api/v1/admin/ops/account-availability",
            ) => Ok(Self::OpsRead),
            (
                &Method::GET,
                "/api/v1/admin/ops/requests"
                | "/api/v1/admin/ops/errors"
                | "/api/v1/admin/ops/errors/{id}"
                | "/api/v1/admin/ops/request-errors"
                | "/api/v1/admin/ops/request-errors/{id}"
                | "/api/v1/admin/ops/request-errors/{id}/upstream-errors"
                | "/api/v1/admin/ops/upstream-errors"
                | "/api/v1/admin/ops/upstream-errors/{id}",
            ) => Ok(Self::OpsErrorsRead),
            (
                &Method::PUT,
                "/api/v1/admin/ops/errors/{id}/resolve"
                | "/api/v1/admin/ops/request-errors/{id}/resolve"
                | "/api/v1/admin/ops/upstream-errors/{id}/resolve",
            ) => Ok(Self::OpsErrorsResolve),
            (
                &Method::GET,
                "/api/v1/admin/ops/alert-rules"
                | "/api/v1/admin/ops/alert-events"
                | "/api/v1/admin/ops/alert-events/{id}",
            ) => Ok(Self::OpsAlertsRead),
            (&Method::PUT, "/api/v1/admin/ops/alert-events/{id}/status")
            | (
                &Method::POST,
                "/api/v1/admin/ops/alert-silences" | "/api/v1/admin/ops/alert-rules",
            )
            | (&Method::PUT | &Method::DELETE, "/api/v1/admin/ops/alert-rules/{id}") => {
                Ok(Self::OpsAlertsWrite)
            }
            (
                &Method::GET,
                "/api/v1/admin/gemini/oauth/capabilities"
                | "/api/v1/admin/ops/system-logs"
                | "/api/v1/admin/ops/system-logs/health"
                | crate::settings::ops::ws::PATH,
            )
            | (
                &Method::POST,
                "/api/v1/admin/ops/runtime/logging/reset" | "/api/v1/admin/ops/system-logs/cleanup",
            ) => Ok(Self::FullAccess),
            (&Method::POST, "/api/v1/admin/accounts/import/codex-session") => {
                Ok(Self::CodexSessionImport)
            }
            (&Method::POST, "/api/v1/admin/openai/refresh-token") => Ok(Self::OpenAITokensRefresh),
            (
                &Method::POST,
                "/api/v1/admin/openai/create-from-codex-pat"
                | "/api/v1/admin/users/{id}/auth-identities"
                | "/api/v1/admin/grok/oauth/refresh-token"
                | "/api/v1/admin/grok/accounts/{id}/refresh"
                | "/api/v1/admin/openai/accounts/{id}/refresh"
                | "/api/v1/admin/accounts/batch-refresh"
                | "/api/v1/admin/accounts/{id}/apply-oauth-credentials"
                | "/api/v1/admin/openai/generate-auth-url"
                | "/api/v1/admin/openai/exchange-code"
                | "/api/v1/admin/openai/create-from-oauth",
            ) => Ok(Self::FullAccess),
            (&Method::POST, "/api/v1/admin/openai/accounts/{id}/referrals/refresh") => {
                Ok(Self::OpenAIReferralRead)
            }
            (&Method::POST, "/api/v1/admin/openai/accounts/{id}/referrals/invite") => {
                Ok(Self::OpenAIReferralInvite)
            }
            (&Method::POST, "/api/v1/admin/openai/accounts/{id}/reset-quota") => {
                Ok(Self::OpenAIQuotaReset)
            }
            (&Method::GET, "/api/v1/admin/openai/accounts/{id}/quota")
            | (&Method::POST, "/api/v1/admin/openai/accounts/{id}/quota/refresh") => {
                Ok(Self::OpenAIQuotaRead)
            }
            (
                &Method::GET,
                "/api/v1/admin/accounts/{id}/model-fingerprint"
                | "/api/v1/admin/accounts/{id}/model-fingerprint/history"
                | "/api/v1/admin/accounts/{id}/model-fingerprint/schedule",
            ) => Ok(Self::FingerprintRead),
            (
                &Method::GET,
                "/api/v1/admin/accounts/{id}/model-fingerprint/models"
                | "/api/v1/admin/accounts/{id}/model-fingerprint/api-keys",
            )
            | (&Method::PUT, "/api/v1/admin/accounts/{id}/model-fingerprint/schedule") => {
                Ok(Self::FingerprintWrite)
            }
            (&Method::GET, "/api/v1/admin/accounts/{id}/usage")
            | (&Method::POST, "/api/v1/admin/accounts/usage/batch") => Ok(Self::AccountUsageRead),
            (
                &Method::GET,
                "/api/v1/admin/payment/dashboard"
                | "/api/v1/admin/payment/orders"
                | "/api/v1/admin/payment/orders/{id}",
            ) => Ok(Self::PaymentRead),
            (&Method::POST, "/api/v1/admin/payment/orders/{id}/cancel") => Ok(Self::PaymentCancel),
            (&Method::POST, "/api/v1/admin/payment/orders/{id}/retry") => Ok(Self::PaymentFulfill),
            (&Method::POST, "/api/v1/admin/payment/orders/{id}/refund/query") => {
                Ok(Self::PaymentRefund)
            }
            (
                &Method::GET,
                "/api/v1/admin/redeem-codes"
                | "/api/v1/admin/redeem-codes/export"
                | "/api/v1/admin/redeem-codes/stats",
            )
            | (&Method::GET | &Method::DELETE, "/api/v1/admin/redeem-codes/{id}")
            | (
                &Method::POST,
                "/api/v1/admin/redeem-codes/generate"
                | "/api/v1/admin/redeem-codes/create-and-redeem"
                | "/api/v1/admin/redeem-codes/batch-update"
                | "/api/v1/admin/redeem-codes/batch-delete"
                | "/api/v1/admin/redeem-codes/{id}/expire",
            )
            | (
                &Method::GET,
                "/api/v1/admin/accounts/{id}/scheduled-test-plans"
                | "/api/v1/admin/scheduled-test-plans/{id}/results",
            )
            | (
                &Method::POST,
                "/api/v1/admin/scheduled-test-plans"
                | "/api/v1/admin/accounts/{id}/model-fingerprint"
                | "/api/v1/admin/accounts/{id}/model-fingerprint/{job_id}/cancel",
            )
            | (&Method::PUT | &Method::DELETE, "/api/v1/admin/scheduled-test-plans/{id}")
            | (&Method::GET | &Method::PUT, "/api/v1/admin/payment/config")
            | (&Method::DELETE, "/api/v1/admin/payment/orders/{id}") => Ok(Self::FullAccess),
            (&Method::GET, "/api/v1/admin/payment/plans") => Ok(Self::PaymentPlansRead),
            (&Method::POST, "/api/v1/admin/payment/plans")
            | (&Method::PUT | &Method::DELETE, "/api/v1/admin/payment/plans/{id}") => {
                Ok(Self::PaymentPlansWrite)
            }
            (
                &Method::POST,
                "/api/v1/admin/subscriptions/assign" | "/api/v1/admin/subscriptions/bulk-assign",
            ) => Ok(Self::SubscriptionAssign),
            (&Method::POST, "/api/v1/admin/subscriptions/{id}/extend") => {
                Ok(Self::SubscriptionExtend)
            }
            (&Method::POST, "/api/v1/admin/subscriptions/{id}/reset-quota") => {
                Ok(Self::SubscriptionReset)
            }
            (&Method::POST, "/api/v1/admin/subscriptions/{id}/restore") => {
                Ok(Self::SubscriptionRestore)
            }
            (&Method::POST, "/api/v1/admin/subscriptions/{id}/revoke")
            | (&Method::DELETE, "/api/v1/admin/subscriptions/{id}") => Ok(Self::SubscriptionRevoke),
            (
                &Method::GET,
                "/api/v1/admin/subscriptions"
                | "/api/v1/admin/subscriptions/{id}"
                | "/api/v1/admin/subscriptions/{id}/progress"
                | "/api/v1/admin/groups/{id}/subscriptions"
                | "/api/v1/admin/users/{id}/subscriptions",
            ) => Ok(Self::SubscriptionRead),
            (
                &Method::GET,
                "/api/v1/admin/usage"
                | "/api/v1/admin/usage/stats"
                | "/api/v1/admin/users/{id}/usage",
            ) => Ok(Self::UsageRead),
            (
                &Method::GET,
                "/api/v1/admin/users"
                | "/api/v1/admin/users/{id}"
                | "/api/v1/admin/users/{id}/rpm-status"
                | "/api/v1/admin/users/{id}/attributes",
            ) => Ok(Self::UsersRead),
            (&Method::GET | &Method::POST, "/api/v1/admin/users/level-rules")
            | (
                &Method::GET | &Method::PUT | &Method::DELETE,
                "/api/v1/admin/users/level-rules/{id}",
            )
            | (&Method::GET | &Method::PUT, "/api/v1/admin/users/{id}/level-rules")
            | (&Method::GET, "/api/v1/admin/users/level-rules/{id}/members")
            | (&Method::PUT, "/api/v1/admin/users/level-rules/{id}/default")
            | (
                &Method::POST,
                "/api/v1/admin/users/level-profiles/batch"
                | "/api/v1/admin/users/level-rules/assignments/batch",
            ) => Ok(Self::FullAccess),
            (&Method::GET, "/api/v1/admin/users/{id}/balance-history") => Ok(Self::BalanceRead),
            (&Method::POST, "/api/v1/admin/users/{id}/balance") => Ok(Self::BalanceWrite),
            (&Method::GET, "/api/v1/admin/users/{id}/platform-quotas") => Ok(Self::UserQuotasRead),
            (&Method::PUT, "/api/v1/admin/users/{id}/platform-quotas")
            | (&Method::POST, "/api/v1/admin/users/{id}/platform-quotas/reset") => {
                Ok(Self::UserQuotasWrite)
            }
            (
                &Method::GET,
                "/api/v1/admin/proxies"
                | "/api/v1/admin/proxies/all"
                | "/api/v1/admin/proxies/{id}",
            ) => Ok(Self::ProxyRead),
            (
                &Method::GET,
                "/api/v1/admin/announcements"
                | "/api/v1/admin/announcements/{id}"
                | "/api/v1/admin/announcements/{id}/read-status",
            ) => Ok(Self::AnnouncementRead),
            (&Method::POST, "/api/v1/admin/announcements")
            | (&Method::PUT, "/api/v1/admin/announcements/{id}") => Ok(Self::AnnouncementWrite),
            (&Method::DELETE, "/api/v1/admin/announcements/{id}") => Ok(Self::AnnouncementDelete),
            (&Method::GET, "/api/v1/admin/groups/{id}/rate-multipliers") => {
                Ok(Self::GroupConfigRead)
            }
            (
                &Method::PUT | &Method::DELETE,
                "/api/v1/admin/groups/{id}/rate-multipliers"
                | "/api/v1/admin/groups/{id}/rpm-overrides",
            ) => Ok(Self::FullAccess),
            (&Method::PUT, "/api/v1/admin/groups/{id}") => Ok(Self::GroupModelsWrite),
            (
                &Method::GET,
                "/api/v1/admin/groups" | "/api/v1/admin/groups/all" | "/api/v1/admin/groups/{id}",
            ) => Ok(Self::GroupDetail),
            (&Method::GET, "/api/v1/admin/groups/{id}/models-list-candidates") => {
                Ok(Self::GroupModelCandidates)
            }
            (&Method::GET, "/api/v1/admin/groups/models-list-candidates") => {
                Ok(Self::ModelDefaultsRead)
            }
            (
                &Method::GET,
                "/api/v1/admin/promo-codes"
                | "/api/v1/admin/promo-codes/{id}"
                | "/api/v1/admin/promo-codes/{id}/usages",
            ) => Ok(Self::PromoRead),
            (&Method::POST, "/api/v1/admin/promo-codes")
            | (&Method::PUT, "/api/v1/admin/promo-codes/{id}") => Ok(Self::PromoWrite),
            (&Method::DELETE, "/api/v1/admin/promo-codes/{id}") => Ok(Self::PromoDelete),
            (
                &Method::GET,
                "/api/v1/admin/cn-providers/accounts/{id}/balance"
                | "/api/v1/admin/grok/runtime-sanity"
                | "/api/v1/admin/grok/oauth/capabilities"
                | "/api/v1/admin/grok/accounts/{id}/quota"
                | "/api/v1/admin/cn-providers/accounts/{id}/quota"
                | "/api/v1/admin/backups"
                | "/api/v1/admin/backups/schedule"
                | "/api/v1/admin/backups/{id}"
                | "/api/v1/admin/backups/{id}/download-url"
                | "/api/v1/admin/audit-logs"
                | "/api/v1/admin/usage/cleanup-tasks"
                | "/api/v1/admin/audit-logs/{id}"
                | "/api/v1/admin/audit-logs/clear"
                | crate::affiliates::CUSTOM_USERS
                | crate::affiliates::USER_LOOKUP
                | crate::affiliates::REBATES
                | crate::affiliates::INVITES
                | crate::affiliates::TRANSFERS
                | crate::affiliates::OVERVIEW
                | crate::affiliates::PREVIEW
                | crate::affiliates::PROGRESS,
            )
            | (&Method::PUT | &Method::DELETE, crate::affiliates::CUSTOM_USER)
            | (
                &Method::POST,
                "/api/v1/admin/usage/cleanup-tasks"
                | "/api/v1/admin/usage/cleanup-tasks/{id}/cancel"
                | "/api/v1/admin/dashboard/aggregation/backfill"
                | crate::affiliates::BATCH_RATE,
            )
            | (&Method::PUT, "/api/v1/admin/backups/schedule")
            | (&Method::POST, "/api/v1/admin/backups" | "/api/v1/admin/backups/{id}/restore")
            | (&Method::DELETE, "/api/v1/admin/backups/{id}")
            | (&Method::POST, "/api/v1/admin/audit-logs/clear" | crate::affiliates::BACKFILL) => {
                Ok(Self::FullAccess)
            }
            (
                &Method::GET | &Method::PUT,
                "/api/v1/admin/backups/s3-config" | "/api/v1/admin/backups/image-storage",
            )
            | (
                &Method::POST,
                "/api/v1/admin/backups/s3-config/test" | "/api/v1/admin/backups/image-storage/test",
            ) => Ok(Self::FullAccess),
            _ => Err(Error::KeyPermission),
        }
    }
    pub(crate) fn authorize(self, policy: &str) -> Result<AdminReader, Error> {
        let p: crate::settings::ScopedKeyPolicy =
            serde_json::from_str(policy).map_err(|_| Error::InvalidAdminKey)?;
        self.authorize_policy(&p)
    }
    pub(crate) fn authorize_policy(
        self,
        p: &crate::settings::ScopedKeyPolicy,
    ) -> Result<AdminReader, Error> {
        if !p.full_access {
            let required = match self {
                Self::PaymentRead => "payment.read",
                Self::PaymentCancel => "payment.cancel",
                Self::PaymentFulfill => "payment.fulfill",
                Self::PaymentRefund => "payment.refund",
                Self::PaymentPlansRead => "payment.plans.read",
                Self::PaymentPlansWrite => "payment.plans.write",
                Self::SubscriptionAssign => "subscriptions.assign",
                Self::SubscriptionExtend => "subscriptions.extend",
                Self::SubscriptionReset => "subscriptions.reset",
                Self::SubscriptionRestore => "subscriptions.restore",
                Self::SubscriptionRevoke => "subscriptions.revoke",
                Self::SubscriptionRead => "subscriptions.read",
                Self::SystemRead => "system.read",
                Self::DashboardRead => "dashboard.read",
                Self::OpsRead => "ops.read",
                Self::OpsErrorsRead => "ops.errors.read",
                Self::OpsErrorsResolve => "ops.errors.resolve",
                Self::OpsAlertsRead => "ops.alerts.read",
                Self::OpsAlertsWrite => "ops.alerts.write",
                Self::UsageRead => "usage.read",
                Self::OpenAITokensRefresh => "openai.tokens.refresh",
                Self::CodexSessionImport => {
                    return p
                        .group_rule("accounts.create", None)
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::OpenAIReferralRead | Self::OpenAIReferralInvite => {
                    let action = if matches!(self, Self::OpenAIReferralRead) {
                        "openai.referrals.read"
                    } else {
                        "openai.referrals.invite"
                    };
                    return p
                        .group_rule(action, None)
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::OpenAIQuotaReset => {
                    return p
                        .group_rule("openai.quota.reset", None)
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::OpenAIQuotaRead => {
                    return p
                        .group_rule("openai.quota.read", None)
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::AccountCreate
                | Self::AccountEdit
                | Self::FingerprintRead
                | Self::FingerprintWrite
                | Self::AccountBulkEdit
                | Self::AccountStatus
                | Self::AccountDelete
                | Self::AccountRefresh
                | Self::AccountRecover => {
                    let actions: &[&str] = match self {
                        Self::AccountCreate => &["accounts.create"],
                        Self::AccountBulkEdit => &["accounts.models.write", "accounts.login.write"],
                        Self::FingerprintRead => &["accounts.fingerprint.read"],
                        Self::FingerprintWrite => &["accounts.fingerprint.write"],
                        Self::AccountStatus => &["accounts.status"],
                        Self::AccountDelete => &["accounts.delete"],
                        Self::AccountRefresh => &["accounts.refresh"],
                        Self::AccountRecover => &["accounts.recover"],
                        _ => &[
                            "accounts.models.write",
                            "accounts.network",
                            "accounts.credentials",
                            "accounts.login.write",
                            "accounts.update",
                            "accounts.status",
                            "accounts.schedule",
                            "accounts.rate.write",
                            "accounts.groups",
                        ],
                    };
                    return actions
                        .iter()
                        .any(|pname| p.group_rule(pname, None))
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::AccountRead | Self::AccountDetail => {
                    let read = p.group_rule("accounts.read", None);
                    let identity = matches!(self, Self::AccountDetail)
                        && p.group_rule("accounts.identity.read", None);
                    return (read || identity)
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::AccountLoginRead => {
                    return p
                        .group_rule("accounts.login.read", None)
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::AccountUsageRead => {
                    return p
                        .group_rule("accounts.usage.read", None)
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::UsersRead => "users.read",
                Self::BalanceRead => "users.balance.read",
                Self::BalanceWrite => "users.balance.write",
                Self::UserQuotasRead => "users.quotas.read",
                Self::UserQuotasWrite => "users.quotas.write",
                Self::ProxyRead => "proxies.read",
                Self::AnnouncementRead => "announcements.read",
                Self::AnnouncementWrite => "announcements.write",
                Self::AnnouncementDelete => "announcements.delete",
                Self::GroupConfigRead => "groups.read",
                Self::GroupModelsWrite => {
                    return p
                        .group_rule("groups.models.write", None)
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::GroupDetail => {
                    return p
                        .reads_group_detail()
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::GroupModelCandidates => {
                    return p
                        .allows_model_candidates(None)
                        .then_some(AdminReader { restricted: true })
                        .ok_or(Error::KeyPermission);
                }
                Self::ModelDefaultsRead => "models.defaults.read",
                Self::PromoRead => "promo.read",
                Self::PromoWrite => "promo.write",
                Self::PromoDelete => "promo.delete",
                Self::FullAccess => return Err(Error::KeyPermission),
            };
            if !p
                .global_permissions
                .as_ref()
                .is_some_and(|ps| ps.iter().any(|s| s == required))
            {
                return Err(Error::KeyPermission);
            }
        }
        Ok(AdminReader {
            restricted: !p.full_access,
        })
    }
}
