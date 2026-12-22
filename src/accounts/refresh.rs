use super::connection_test::ProbeActor;
use super::{Error, Result, account_id, crypto, dto, gemini_oauth, list, record_change, tiers};
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use crate::{Store, proxies};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Response,
};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::time::Duration;
pub(super) mod anthropic;
pub(super) use anthropic::rotate_due_token;
pub(super) mod antigravity;
pub(super) mod dispatch;
pub(super) mod grok;
pub(super) mod openai;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Endpoint {
    General,
    OpenAI,
    Grok,
}

#[derive(sqlx::FromRow)]
struct Account {
    platform: String,
    kind: String,
    proxy_id: Option<String>,
    parent_account_id: Option<String>,
    envelope: Vec<u8>,
}

impl Account {
    async fn load(db: &mut SqliteConnection, id: &str) -> Result<Self> {
        sqlx::query_as("SELECT a.platform,a.account_type AS kind,a.proxy_id,a.parent_account_id,d.envelope
            FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL")
            .bind(id).fetch_optional(db).await?.ok_or(Error::ProxyFailure(StatusCode::NOT_FOUND,"","Account not found"))
    }
    fn validate(&self, endpoint: Endpoint) -> Result<()> {
        if endpoint == Endpoint::Grok {
            if self.platform != "grok" {
                return Err(Error::Bad(
                    "Account platform does not match Grok OAuth endpoint",
                ));
            }
            if !matches!(self.kind.as_str(), "oauth" | "setup-token") {
                return Err(Error::Bad("Cannot refresh non-OAuth account credentials"));
            }
        }
        if endpoint == Endpoint::OpenAI {
            if self.platform != "openai" {
                return Err(Error::Bad("Account platform does not match OAuth endpoint"));
            }
            if !matches!(self.kind.as_str(), "oauth" | "setup-token") {
                return Err(Error::Bad("Cannot refresh non-OAuth account credentials"));
            }
            if self.parent_account_id.is_some() {
                return Err(Error::Bad(
                    "Cannot refresh spark shadow account; its credentials are managed by the parent account",
                ));
            }
        }
        if !matches!(self.kind.as_str(), "oauth" | "setup-token") {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "NOT_OAUTH",
                "cannot refresh non-OAuth account",
            ));
        }
        if self.parent_account_id.is_some() {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "SPARK_SHADOW_NO_REFRESH",
                "cannot refresh spark shadow account; its credentials are managed by the parent account",
            ));
        }
        if !super::managed_platform(&self.platform) {
            return Err(CHANGED);
        }
        if self.kind != "oauth" {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "OPENAI_OAUTH_INVALID_ACCOUNT_TYPE",
                "account is not an OAuth account",
            ));
        }
        Ok(())
    }
}

const CHANGED: Error = Error::ProxyFailure(
    StatusCode::CONFLICT,
    "ACCOUNT_REFRESH_CONFLICT",
    "account changed during credential refresh",
);

const RELEASE: &str = "DELETE FROM account_refresh_attempts WHERE account_id=? AND attempt_id=?";

pub(super) struct Lease {
    pool: sqlx::SqlitePool,
    id: String,
    key: String,
    armed: bool,
}
impl Lease {
    pub(super) async fn claim(
        pool: &sqlx::SqlitePool,
        db: &mut SqliteConnection,
        id: &str,
    ) -> Result<Option<Self>> {
        let key = uuid::Uuid::now_v7().to_string();
        let claimed=sqlx::query("INSERT INTO account_refresh_attempts(account_id,attempt_id,expires_at) VALUES(?,?,unixepoch()+900)
            ON CONFLICT(account_id) DO UPDATE SET attempt_id=excluded.attempt_id,expires_at=excluded.expires_at WHERE account_refresh_attempts.expires_at<=unixepoch()")
            .bind(id).bind(&key).execute(db).await?;
        Ok((claimed.rows_affected() == 1).then(|| Self {
            pool: pool.clone(),
            id: id.to_owned(),
            key,
            armed: true,
        }))
    }
    pub(super) async fn release_on(&self, db: &mut SqliteConnection) -> Result<bool> {
        Ok(sqlx::query(RELEASE)
            .bind(&self.id)
            .bind(&self.key)
            .execute(db)
            .await?
            .rows_affected()
            == 1)
    }
    pub(super) fn disarm(&mut self) {
        self.armed = false;
    }
    pub(super) async fn cleanup(&mut self) -> Result<()> {
        sqlx::query(RELEASE)
            .bind(&self.id)
            .bind(&self.key)
            .execute(&self.pool)
            .await?;
        self.disarm();
        Ok(())
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if self.armed
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            // Cancellation can drop the request during a network call. Only release its own lease.
            let (pool, id, key) = (self.pool.clone(), self.id.clone(), self.key.clone());
            runtime.spawn(async move {
                let _ = sqlx::query(RELEASE).bind(id).bind(key).execute(&pool).await;
            });
        }
    }
}

pub(super) async fn busy(db: &mut SqliteConnection, id: &str) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM account_refresh_attempts WHERE account_id=? AND expires_at>unixepoch())"
    ).bind(id).fetch_one(db).await?)
}

pub(super) async fn wait_for_lease(pool: &sqlx::SqlitePool, id: &str) -> Result<()> {
    loop {
        if !busy(&mut *pool.acquire().await?, id).await? {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
}

struct Attempt {
    account: Account,
    original: dto::PrivateFields,
    lease: Lease,
    client: reqwest::Client,
    proxy_url: Option<reqwest::Url>,
}

pub(super) async fn rotate_google_account_token(
    store: &Store,
    platform: &str,
    id: &str,
    envelope: &[u8],
    proxy: Option<&str>,
    lookup_project: bool,
) -> Result<()> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let account = Account::load(&mut tx, id).await?;
    if !matches!(platform, "gemini" | "antigravity")
        || account.platform != platform
        || account.kind != "oauth"
        || account.parent_account_id.is_some()
        || account.envelope != envelope
        || account.proxy_id.as_deref() != proxy
    {
        return Err(CHANGED);
    }
    let fields = crypto::open(&store.1, id, envelope)?;
    rotate_selected_oauth(store, tx, id, account, fields, lookup_project).await
}

pub(super) async fn after_crs(
    store: &Store,
    actor: &crate::auth::scoped::AdminCredential,
    id: &str,
    envelope: &[u8],
) -> axum::response::Result<()> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    super::crs::authorize(actor, &mut tx).await?;
    let account = Account::load(&mut tx, id).await?;
    if account.envelope != envelope
        || account.parent_account_id.is_some()
        || account.kind != "oauth"
        || account.platform != "openai"
    {
        return Err(CHANGED.into());
    }
    let fields = crypto::open(&store.1, id, envelope)?;
    let mut attempt = Attempt::start(store, &mut tx, id, account, fields).await?;
    tx.commit().await.map_err(Error::from)?;
    let patch = openai::rotate(
        &attempt.original.credentials,
        &attempt.client,
        attempt.proxy_url.is_some(),
    )
    .await?;
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    super::crs::authorize(actor, &mut tx).await?;
    if !attempt.lease.release_on(&mut tx).await? {
        return Err(CHANGED.into());
    }
    attempt.apply_patch(&mut tx, store, id, &patch).await?;
    tx.commit().await.map_err(Error::from)?;
    attempt.lease.disarm();
    Ok(())
}

async fn rotate_selected_oauth(
    store: &Store,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
    account: Account,
    fields: dto::PrivateFields,
    lookup_project: bool,
) -> Result<()> {
    let mut attempt = Attempt::start(store, &mut tx, id, account, fields).await?;
    if attempt.account.proxy_id.is_some() && attempt.proxy_url.is_none() {
        return Err(CHANGED);
    }
    tx.commit().await?;
    let store = store.clone();
    let id = id.to_owned();
    // Persist an issued replacement even if the browser closes the picker.
    tokio::spawn(async move {
        let patch = match attempt.account.platform.as_str() {
            "gemini" => {
                gemini_oauth::rotate(&store.8.gemini_oauth, &attempt.original, &attempt.client)
                    .await?
            }
            "antigravity" => {
                antigravity::rotate(&attempt.original, &attempt.client, lookup_project)
                    .await?
                    .0
            }
            _ => return Err(CHANGED),
        };
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        if !attempt.lease.release_on(&mut tx).await? {
            return Err(CHANGED);
        }
        attempt.apply_patch(&mut tx, &store, &id, &patch).await?;
        tx.commit().await?;
        attempt.lease.disarm();
        Ok(())
    })
    .await
    .map_err(|_| Error::Storage)?
}

impl Attempt {
    async fn acquire(
        store: &Store,
        who: &ProbeActor,
        id: &str,
        endpoint: Endpoint,
    ) -> Result<Self> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        who.authorize(&mut tx, id).await?;
        let account = Account::load(&mut tx, id)
            .await
            .map_err(|error| match error {
                Error::ProxyFailure(StatusCode::NOT_FOUND, _, _)
                    if endpoint != Endpoint::General =>
                {
                    Error::ProxyFailure(
                        StatusCode::NOT_FOUND,
                        "ACCOUNT_NOT_FOUND",
                        "account not found",
                    )
                }
                other => other,
            })?;
        account.validate(endpoint)?;
        let original = crypto::open(&store.1, id, &account.envelope)?;
        if matches!(who, ProbeActor::PoolInspection)
            && (!openai::has_refresh_token(&original.credentials)
                || openai::personal(&original.credentials)
                || !super::pool_monitor::recoverable(&original.error_message))
        {
            return Err(Error::Bad("Interactive authorization required"));
        }
        let attempt = Self::start(store, &mut tx, id, account, original).await?;
        tx.commit().await?;
        Ok(attempt)
    }

    async fn start(
        store: &Store,
        db: &mut SqliteConnection,
        id: &str,
        account: Account,
        original: dto::PrivateFields,
    ) -> Result<Self> {
        let lease = Lease::claim(&store.0, db, id)
            .await?
            .ok_or(Error::ProxyFailure(
                StatusCode::CONFLICT,
                "ACCOUNT_REFRESH_IN_PROGRESS",
                "account credential refresh already in progress",
            ))?;
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30));
        let proxy_url = match &account.proxy_id {
            Some(id) => proxies::oauth_proxy_url(db, &store.1, id).await?,
            None => None,
        };
        if account.platform == "grok" && account.proxy_id.is_some() && proxy_url.is_none() {
            return Err(grok::MISSING_PROXY);
        }
        if let Some(url) = &proxy_url {
            builder = builder.proxy(reqwest::Proxy::all(url.clone()).map_err(|_| Error::Storage)?);
        }
        let client = builder.build().map_err(|_| Error::Storage)?;
        Ok(Self {
            account,
            original,
            proxy_url,
            lease,
            client,
        })
    }

    // Keep the same lease across the two commits so another refresh cannot consume
    // the replacement token while optional subscription lookups are in progress.
    async fn checkpoint(
        &mut self,
        store: &Store,
        who: &ProbeActor,
        id: &str,
        patch: &dto::Object,
    ) -> Result<()> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        who.authorize(&mut tx, id).await?;
        let owned: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM account_refresh_attempts WHERE account_id=? AND attempt_id=?)")
            .bind(id).bind(&self.lease.key).fetch_one(&mut *tx).await?;
        if !owned {
            return Err(CHANGED);
        }
        self.apply_patch(&mut tx, store, id, patch).await?;
        tx.commit().await?;
        self.original.credentials.extend(patch.clone());
        Ok(())
    }

    async fn apply_patch(
        &self,
        db: &mut SqliteConnection,
        store: &Store,
        id: &str,
        patch: &dto::Object,
    ) -> Result<()> {
        let current = Account::load(db, id).await?;
        if current.platform != self.account.platform
            || current.kind != self.account.kind
            || current.proxy_id != self.account.proxy_id
            || current.parent_account_id.is_some()
        {
            return Err(CHANGED);
        }
        if matches!(current.platform.as_str(), "openai" | "grok")
            && let Some(proxy) = &current.proxy_id
            && proxies::oauth_proxy_url(db, &store.1, proxy).await? != self.proxy_url
        {
            return Err(CHANGED);
        }
        let mut fields = crypto::open(&store.1, id, &current.envelope)?;
        let changed = |key: &str| fields.credentials.get(key) != self.original.credentials.get(key);
        let grok = current.platform == "grok";
        if [
            "refresh_token",
            "access_token",
            "oauth_type",
            "project_id",
            "tier_id",
        ]
        .into_iter()
        .chain(patch.keys().map(String::as_str))
        .filter(|key| !(grok && *key == "base_url"))
        .any(changed)
        {
            return Err(CHANGED);
        }
        if grok
            && [
                "client_id",
                "sub",
                "team_id",
                "email",
                "id_token",
                "expires_at",
            ]
            .into_iter()
            .any(changed)
        {
            return Err(CHANGED);
        }
        let preserve_base = grok && changed("base_url");
        if current.platform == "openai" {
            // A PAT must not inherit an OAuth secret from a concurrent edit.
            for key in [
                "auth_mode",
                "openai_auth_mode",
                "chatgpt_account_id",
                "organization_id",
                "plan_type",
                "subscription_expires_at",
            ]
            .into_iter()
            .chain(openai::OAUTH_FIELDS)
            {
                if fields.credentials.get(key) != self.original.credentials.get(key) {
                    return Err(CHANGED);
                }
            }
            if openai::personal(&self.original.credentials) {
                openai::clear_oauth(&mut fields.credentials);
            }
        }
        if patch.is_empty() {
            return Ok(());
        }
        let same_grant =
            grok && current.kind == "oauth" && grok::same_grant(&fields.credentials, patch);
        for (key, value) in patch {
            // A default endpoint only fills the original blank. Preserve a concurrent edit.
            if preserve_base && key == "base_url" {
                continue;
            }
            fields.credentials.insert(key.clone(), value.clone());
        }
        if grok && current.kind == "oauth" {
            grok::persist_rotation(db, store, id, &mut fields, same_grant).await?;
        } else {
            persist(db, store, id, &current.platform, &current.kind, &mut fields).await?;
        }
        Ok(())
    }

    async fn finish_rotation(
        &mut self,
        store: &Store,
        who: &ProbeActor,
        id: &str,
        mut patch: dto::Object,
    ) -> Result<Value> {
        if self.account.platform == "openai" && !openai::personal(&self.original.credentials) {
            let exchanged = openai::has_refresh_token(&self.original.credentials);
            // Restricted refresh publishes the credential change only after its final
            // account-scope check. Metadata lookup still runs outside the transaction.
            let checkpoint = exchanged && !matches!(who, ProbeActor::ScopedRefresh(_));
            if checkpoint {
                self.checkpoint(store, who, id, &patch).await?;
            }
            if matches!(who, ProbeActor::ScopedRefresh(_)) {
                let mut tx = store.0.begin().await?;
                who.authorize(&mut tx, id).await?;
                tx.commit().await?;
            }
            openai::account_info::enrich(&self.client, &mut patch).await;
            if checkpoint {
                patch.retain(|key, value| self.original.credentials.get(key) != Some(value));
            }
        }
        self.finish_for_actor(store, who, id, patch).await
    }

    async fn finish_for_actor(
        &mut self,
        store: &Store,
        who: &super::connection_test::ProbeActor,
        id: &str,
        patch: Map<String, Value>,
    ) -> Result<Value> {
        let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
        who.authorize(&mut tx, id).await?;
        if !self.lease.release_on(&mut tx).await? {
            return Err(CHANGED);
        }
        self.apply_patch(&mut tx, store, id, &patch).await?;
        let result = if matches!(who, ProbeActor::PoolInspection) {
            super::recovery::change_on(&mut tx, store, id, super::recovery::Action::ClearError).await?;
            Value::Null
        } else if matches!(who, ProbeActor::ScopedRefresh(_)) {
            let status: String =
                sqlx::query_scalar("SELECT status FROM upstream_account_data WHERE account_id=?")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
            serde_json::json!({"id":id,"status":status})
        } else {
            list::detail(&mut tx, store, id).await?
        };
        tx.commit().await?;
        self.lease.disarm();
        Ok(result)
    }
}

pub(super) async fn persist(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    platform: &str,
    kind: &str,
    fields: &mut dto::PrivateFields,
) -> Result<String> {
    dto::sanitize_credentials(&mut fields.credentials);
    let stamp:String=sqlx::query_scalar("UPDATE upstream_account_data SET envelope=?,credential_tag=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=? RETURNING updated_at")
            .bind(crypto::seal(&store.1,id,fields)?).bind(crypto::credential_tag(&store.1,platform,kind,&fields.credentials)?)
            .bind(id).fetch_one(&mut *db).await?;
    tiers::save(db, id, &tiers::resolve(platform, fields, &stamp)).await?;
    record_change(db, id).await?;
    Ok(stamp)
}

fn scoped_error(error: Error) -> Error {
    match error {
        Error::Authorization(_) | Error::ProxyFailure(StatusCode::LOCKED, ..) => error,
        Error::ProxyFailure(status, ..)
            if !matches!(
                status,
                StatusCode::BAD_REQUEST
                    | StatusCode::FORBIDDEN
                    | StatusCode::NOT_FOUND
                    | StatusCode::CONFLICT
                    | StatusCode::SERVICE_UNAVAILABLE
            ) =>
        {
            Error::ProxyFailure(StatusCode::BAD_GATEWAY, "", "上游刷新失败")
        }
        other => super::edit::scoped::public_error(other),
    }
}

pub(super) async fn handle(
    State(store): State<Store>,
    admin: AdminCredential,
    Path(raw): Path<String>,
    axum::Extension(zone): axum::Extension<chrono_tz::Tz>,
) -> Result<Response> {
    let mut access = store.0.begin().await?;
    let (owner, policy) = admin
        .policy_on(&mut access, ScopedPermission::AccountRefresh)
        .await
        .map_err(Error::Authorization)?;
    proxies::require_acknowledgement(&mut access, &owner).await?;
    access.commit().await?;
    let result = match (admin, policy) {
        (AdminCredential::Key(key), Some(_)) => {
            let id = account_id(&raw)
                .map_err(|_| Error::ProxyFailure(StatusCode::NOT_FOUND, "", "账户不存在"))?;
            // Keep the grant and its writeback together if the caller disconnects.
            // The deadline lives inside the task so a timed-out exchange cannot write later.
            let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
            tokio::spawn(async move {
                tokio::time::timeout_at(
                    deadline,
                    run_on(
                        &store,
                        ProbeActor::ScopedRefresh(key),
                        &id,
                        Endpoint::General,
                    ),
                )
                .await
                .map_err(|_| Error::ProxyFailure(StatusCode::BAD_GATEWAY, "", "上游刷新失败"))?
                .map_err(scoped_error)
            })
            .await
            .map_err(|_| Error::Storage)??
        }
        (admin, _) => {
            let id = account_id(&raw)?;
            let actor = ProbeActor::Admin(super::FullAdmin(admin));
            let result = run_on(&store, actor.clone(), &id, Endpoint::General).await?;
            // Privacy updates may await another network response after committing
            // the grant. Check the same principal before returning administrator data.
            let mut tx = store.0.begin().await?;
            actor.authorize(&mut tx, &id).await?;
            let reply = if result.get("warning").is_some() {
                result
            } else {
                let mut info = list::detail(&mut tx, &store, &id).await?;
                crate::usage_history::attach_window_costs(
                    &mut tx,
                    std::slice::from_mut(&mut info),
                    zone,
                )
                .await;
                info
            };
            tx.commit().await?;
            reply
        }
    };
    Ok(proxies::success(result))
}

pub(super) async fn inspect_account(store: &Store, id: &str) -> Result<()> {
    run_on(store, ProbeActor::PoolInspection, id, Endpoint::OpenAI).await?;
    Ok(())
}

pub(super) async fn run(store: &Store, admin: &super::FullAdmin, id: &str) -> Result<Value> {
    run_on(
        store,
        ProbeActor::Admin(admin.clone()),
        id,
        Endpoint::General,
    )
    .await
}

pub(super) async fn openai_account(
    State(store): State<Store>,
    admin: super::FullAdmin,
    Path(raw): Path<String>,
) -> Result<Response> {
    let id = account_id(&raw)?;
    Ok(proxies::success(
        run_on(&store, ProbeActor::Admin(admin), &id, Endpoint::OpenAI).await?,
    ))
}

async fn run_on(store: &Store, actor: ProbeActor, id: &str, endpoint: Endpoint) -> Result<Value> {
    let restricted = matches!(actor, ProbeActor::ScopedRefresh(_));
    let attempt = Attempt::acquire(store, &actor, id, endpoint).await?;
    if !restricted
        && attempt.account.platform == "openai"
        && !openai::personal(&attempt.original.credentials)
        && openai::has_refresh_token(&attempt.original.credentials)
    {
        // A disconnected client cannot tell whether the provider consumed the
        // refresh token. Keep the existing lease through exchange and writeback.
        let store = store.clone();
        let id = id.to_owned();
        return tokio::spawn(async move {
            rotate_and_save(&store, &actor, &id, endpoint, attempt).await
        })
        .await
        .map_err(|_| Error::Storage)?;
    }
    rotate_and_save(store, &actor, id, endpoint, attempt).await
}

async fn rotate_and_save(
    store: &Store,
    actor: &ProbeActor,
    id: &str,
    endpoint: Endpoint,
    mut attempt: Attempt,
) -> Result<Value> {
    let restricted = matches!(actor, ProbeActor::ScopedRefresh(_));
    let rotation = openai::rotate(
        &attempt.original.credentials,
        &attempt.client,
        attempt.proxy_url.is_some(),
    )
    .await;
    let result = match rotation {
        Ok(patch) => {
            match attempt.finish_rotation(store, actor, id, patch).await {
                Ok(mut account) => {
                    if endpoint == Endpoint::General {
                        // Privacy is best effort and must only run after the credential commit.
                        if restricted {
                            let (store, actor, id) = (store.clone(), actor.clone(), id.to_owned());
                            tokio::spawn(async move {
                                let _ = super::privacy::after_refresh(&store, &actor, &id).await;
                            });
                        } else if let Ok(updated) =
                            super::privacy::after_refresh(store, actor, id).await
                        {
                            account = updated;
                        }
                    }
                    Ok(account)
                }
                Err(error) => Err(error),
            }
        }
        Err(error) => {
            if !restricted && attempt.account.platform == "openai" && endpoint == Endpoint::General
            {
                let _ = super::privacy::after_refresh(store, actor, id).await;
            }
            Err(error)
        }
    };
    if result.is_err() {
        attempt.lease.cleanup().await?;
    }
    result
}
