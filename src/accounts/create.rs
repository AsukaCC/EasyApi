pub(super) mod codex;
mod codex_options;
pub(super) mod grok;
mod oauth;
mod privacy;
mod scoped;
pub(super) use oauth::handle as from_oauth;
pub(super) mod pat;
use super::{Error, Result, bulk_groups, crypto, dto, header_overrides, list, login_records};
use crate::{
    Store,
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use sqlx::{Connection, SqliteConnection};

#[derive(Deserialize, Serialize)]
struct Input {
    name: String,
    platform: String,
    #[serde(rename = "type")]
    kind: String,
    credentials: Map<String, Value>,
    notes: Option<String>,
    extra: Option<Map<String, Value>>,
    proxy_id: Option<String>,
    group_ids: Option<Vec<String>>,
    #[serde(default)]
    concurrency: i32,
    #[serde(default)]
    priority: i32,
    rate_multiplier: Option<Number>,
    load_factor: Option<i32>,
    expires_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subscription_deadline_at: Option<i64>,
    auto_pause_on_expired: Option<bool>,
    upstream_billing_probe_enabled: Option<bool>,
}

impl Input {
    fn normalize_fields(&mut self) -> Result<()> {
        if self.platform == "openai" && self.kind == "apikey" {
            super::retired_fields::api_credentials(&mut self.credentials);
            if let Some(extra) = &mut self.extra {
                super::retired_fields::api_extra(extra);
            }
            self.auto_pause_on_expired = Some(false);
            self.upstream_billing_probe_enabled = None;
        } else {
            super::bulk_openai::prepare_billing_flag(&self.platform, &mut self.extra)?;
        }
        super::model_forwarding::normalize(&self.platform, &mut self.credentials)
            .map_err(super::model_forwarding::account_error)?;
        login_records::normalize(&mut self.credentials)?;
        header_overrides::normalize(&mut self.credentials).map_err(|m| {
            Error::ProxyFailure(StatusCode::BAD_REQUEST, "INVALID_HEADER_OVERRIDE", m)
        })?;
        dto::sanitize_credentials(&mut self.credentials);
        if let Some(extra) = self.extra.as_mut() {
            super::bulk_openai::validate_tier(
                &self.platform,
                &self.kind,
                &self.credentials,
                extra,
            )?;
            super::openai_quota::options::normalize(&self.platform, &self.kind, false, extra)?;
            super::capacity::sanitize_rpm(extra);
            if let Some(header) = extra.get(dto::REQUEST_ID_HEADER) {
                dto::request_id_header(header).map_err(|m| {
                    Error::ProxyFailure(
                        StatusCode::BAD_REQUEST,
                        "INVALID_UPSTREAM_REQUEST_ID_HEADER",
                        m,
                    )
                })?;
            }
            dto::clear_imported_probe_state(extra);
            super::quota::prepare(extra, std::time::SystemTime::now().into())?;
        }
        Ok(())
    }

    async fn insert(
        mut self,
        db: &mut SqliteConnection,
        store: &Store,
        skip_default_group: bool,
    ) -> Result<Value> {
        if !super::managed_platform(&self.platform) {
            return Err(Error::Bad("Unsupported account platform"));
        }
        if !dto::valid_new_name(&self.name)
            || self.platform.is_empty()
            || self.platform.len() > 50
            || !matches!(
                self.kind.as_str(),
                "oauth" | "setup-token" | "apikey" | "upstream"
            )
        {
            return Err(Error::Bad("Invalid request"));
        }
        if self.load_factor.is_some_and(|v| v > 10000) {
            return Err(Error::Bad("load_factor must be <= 10000"));
        }
        let rate = self.rate_multiplier.as_ref().map_or(Ok(10000), |v| {
            crate::groups::account_rate(v)
                .ok_or(Error::Bad("invalid rate_multiplier precision or range"))
        })?;
        self.normalize_fields()?;
        let deadline = super::subscription_deadline::initial(
            &self.credentials,
            self.subscription_deadline_at.or(self.expires_at),
        )?;
        if self.upstream_billing_probe_enabled == Some(true) {
            if !super::billing_probe::eligible(&self.platform, &self.kind) {
                return Err(Error::ProxyFailure(
                    StatusCode::BAD_REQUEST,
                    "UPSTREAM_BILLING_PROBE_ACCOUNT_INVALID",
                    "account is not an API key account",
                ));
            }
            self.extra
                .get_or_insert_with(Map::new)
                .insert("upstream_billing_probe_enabled".into(), true.into());
        }
        if let Some(extra) = &mut self.extra {
            super::retired_fields::discard(extra);
            extra.remove("codex_fingerprint_seed");
        }
        let concurrency = i64::from(self.concurrency);
        let mut groups = self.group_ids.unwrap_or_default();
        if groups.is_empty() && !skip_default_group {
            groups = bulk_groups::default_group(db, &self.platform).await?;
        } else if !groups.is_empty() {
            bulk_groups::validate(db, &groups).await?;
        }
        let id = uuid::Uuid::now_v7().to_string();
        let fields = dto::PrivateFields {
            credentials: self.credentials,
            extra: self.extra,
            notes: self
                .notes
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            error_message: String::new(),
            temp_unschedulable_reason: String::new(),
        };
        let proxy = self
            .proxy_id
            .as_deref()
            .map(|s| {
                proxies::database_uuid(s)
                    .map(|v| v.to_string())
                    .ok_or(Error::Bad("Invalid proxy ID"))
            })
            .transpose()?;
        if let Some(id) = &proxy {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM current_upstream_proxies WHERE id=?)",
            )
            .bind(id)
            .fetch_one(&mut *db)
            .await?;
            if !exists {
                return Err(Error::ProxyFailure(
                    StatusCode::NOT_FOUND,
                    "PROXY_NOT_FOUND",
                    "proxy not found",
                ));
            }
        }
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type,proxy_id) VALUES(?,?,?,?,?)")
            .bind(&id).bind(self.name).bind(&self.platform).bind(&self.kind).bind(proxy).execute(&mut *db).await?;
        let stamp:String=sqlx::query_scalar("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,expires_at,auto_pause,load_factor)
            VALUES(?1,?2,?3,?1,0,?4,?5,?6,?7,?8,?9) RETURNING updated_at")
            .bind(&id).bind(crypto::seal(&store.1,&id,&fields)?).bind(crypto::credential_tag(&store.1,&self.platform,&self.kind,&fields.credentials)?)
            .bind(concurrency).bind(self.priority).bind(rate).bind(deadline).bind(self.auto_pause_on_expired.unwrap_or(true))
            .bind(self.load_factor.filter(|v|*v>0)).fetch_one(&mut *db).await?;
        let tier = super::tiers::resolve(&self.platform, &fields, &stamp);
        sqlx::query("UPDATE upstream_account_data SET subscription_tier=?,opencode_usage_group=?,ollama_usage_group=? WHERE account_id=?")
            .bind(tier)
            .bind(super::opencode::usage::group(&store.1,&self.platform,&self.kind,&fields.credentials))
            .bind(super::ollama::group(&store.1,&self.platform,&self.kind,&fields.credentials))
            .bind(&id)
            .execute(&mut *db)
            .await?;
        super::weekly::save(db, &id, fields.extra.as_ref(), &stamp).await?;
        super::record_change(db, &id).await?;
        if !groups.is_empty() {
            bulk_groups::replace_on(db, &id, &groups).await?;
        }
        list::detail(db, store, &id).await
    }
}

pub(super) async fn create_access(
    store: &Store,
    actor: &AdminCredential,
    permission: ScopedPermission,
) -> axum::response::Result<(
    sqlx::Transaction<'static, sqlx::Sqlite>,
    String,
    Option<crate::settings::ScopedKeyPolicy>,
)> {
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let (owner, policy) = receipt_access_on(&mut tx, actor, permission).await?;
    Ok((tx, owner, policy))
}

pub(super) async fn receipt_access_on(
    db: &mut sqlx::SqliteConnection,
    actor: &AdminCredential,
    permission: ScopedPermission,
) -> axum::response::Result<(String, Option<crate::settings::ScopedKeyPolicy>)> {
    let (owner, policy, key_scope) = match actor {
        AdminCredential::Unrestricted(_) => (actor.actor_on(db, permission).await?, None, None),
        AdminCredential::Key(key) => {
            let (owner, policy) = key.verified_policy(db).await?;
            let access = permission.authorize_policy(&policy)?;
            let scope = key.receipt_scope(&policy)?;
            (owner, access.restricted.then_some(policy), Some(scope))
        }
    };
    if !crate::admin_compliance::accepted_on(db, &owner)
        .await
        .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    Ok((key_scope.unwrap_or(owner), policy))
}

pub(super) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    headers: HeaderMap,
    body: std::result::Result<Bytes, BytesRejection>,
) -> axum::response::Result<Response> {
    let bytes = proxies::body_bytes(body)?;
    let (mut tx, receipt_actor, policy) =
        create_access(&store, &actor, ScopedPermission::AccountCreate).await?;
    if let Some(policy) = policy {
        let (reply, privacy) = scoped::create(&store, &mut tx, &policy, receipt_actor, &bytes)
            .await
            .map_err(super::edit::scoped::public_error)?;
        tx.commit().await.map_err(Error::from)?;
        if let Some((id, scope)) = privacy {
            super::privacy::after_create(store, actor, vec![id], Some(scope));
        }
        return Ok(proxies::success(reply));
    }
    let input: Input = serde_json::from_slice(&bytes).map_err(|_| Error::Bad("Invalid request"))?;
    let key = proxies::create_key(&headers)?;
    let fingerprint = serde_json::to_string(&input).map_err(|_| Error::Storage)?;
    if input.platform == "openai"
        && input.kind == "oauth"
        && input
            .credentials
            .get("access_token")
            .and_then(Value::as_str)
            .is_some_and(|v| !v.trim().is_empty())
    {
        let key = key.to_owned();
        // Continue through receipt finalization if the HTTP client disconnects.
        return tokio::spawn(privacy::create(
            store,
            actor,
            tx,
            receipt_actor,
            key,
            fingerprint,
            input,
        ))
        .await
        .map_err(|_| Error::Storage)?;
    }
    let (reply, created) = proxies::create_once_on(
        &store,
        tx,
        &receipt_actor,
        key,
        proxies::Creation::Account {
            scoped: matches!(actor, AdminCredential::Key(_)),
        },
        &fingerprint,
        async |db| Ok((input.insert(db, &store, false).await?, ())),
    )
    .await?;
    let mut response = proxies::success(reply);
    if created.is_none() {
        response
            .headers_mut()
            .insert("x-idempotency-replayed", HeaderValue::from_static("true"));
    }
    Ok(response)
}

#[derive(Deserialize, Serialize)]
struct Batch {
    accounts: Vec<Input>,
}

#[derive(Default)]
struct AfterCreate {
    openai_privacy: Vec<String>,
}

impl Batch {
    async fn insert(
        self,
        db: &mut SqliteConnection,
        store: &Store,
    ) -> Result<(Value, AfterCreate)> {
        let mut results = Vec::with_capacity(self.accounts.len());
        let mut tasks = AfterCreate::default();
        let mut success = 0;
        for mut item in self.accounts {
            let name = item.name.clone();
            if item
                .rate_multiplier
                .as_ref()
                .and_then(Number::as_f64)
                .is_some_and(|n| n < 0.0)
            {
                results.push(serde_json::json!({"name":name,"success":false,"error":"rate_multiplier must be >= 0"}));
                continue;
            }
            // The upstream bulk handler forwards neither of these single-create options.
            item.load_factor = None;
            item.upstream_billing_probe_enabled = None;
            let openai_privacy = item.platform == "openai" && item.kind == "oauth";
            let mut row = db.begin().await?;
            match item.insert(&mut row, store, false).await {
                Ok(detail) => {
                    let id = detail["id"].as_str().ok_or(Error::Storage)?;
                    row.commit().await?;
                    success += 1;
                    results.push(serde_json::json!({"name":name,"id":id,"success":true}));
                    if openai_privacy {
                        tasks.openai_privacy.push(id.to_owned());
                    }
                }
                Err(error) => {
                    row.rollback().await?;
                    let message = match error {
                        Error::Bad(msg) | Error::ProxyFailure(_, _, msg) => msg.to_owned(),
                        Error::OpenCodeRules(msg) | Error::OpenCodeStoredRules(msg) => msg,
                        Error::Storage => "Account or proxy storage unavailable".into(),
                        other => return Err(other),
                    };
                    results.push(serde_json::json!({"name":name,"success":false,"error":message}));
                }
            }
        }
        Ok((
            serde_json::json!({"success":success,"failed":results.len()-success,"results":results}),
            tasks,
        ))
    }
}

pub(super) async fn batch(
    State(store): State<Store>,
    actor: AdminCredential,
    headers: HeaderMap,
    body: std::result::Result<Bytes, BytesRejection>,
) -> axum::response::Result<Response> {
    let batch: Batch = serde_json::from_slice(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request"))?;
    if batch.accounts.is_empty() {
        return Err(Error::Bad("Invalid request: accounts is required").into());
    }
    for item in &batch.accounts {
        if item.platform == "openai"
            && let Some(value) = item
                .extra
                .as_ref()
                .and_then(|m| m.get(super::bulk_openai::LONG_CONTEXT))
        {
            super::bulk_openai::billing_flag(value)?;
        }
    }
    let key = proxies::create_key(&headers)?;
    let fingerprint = serde_json::to_string(&batch).map_err(|_| Error::Storage)?;
    let (tx, receipt_actor, _) =
        create_access(&store, &actor, ScopedPermission::FullAccess).await?;
    let (reply, created) = proxies::create_once_on(
        &store,
        tx,
        &receipt_actor,
        key,
        proxies::Creation::AccountBatch {
            scoped: matches!(actor, AdminCredential::Key(_)),
        },
        &fingerprint,
        async |db| batch.insert(db, &store).await,
    )
    .await?;
    let mut response = proxies::success(reply);
    match created {
        None => {
            response
                .headers_mut()
                .insert("x-idempotency-replayed", HeaderValue::from_static("true"));
        }
        Some(tasks) => {
            if !tasks.openai_privacy.is_empty() {
                tokio::spawn(async move {
                    for id in tasks.openai_privacy {
                        let _ = super::privacy::apply_for_creator(&store, &actor, &id).await;
                    }
                });
            }
        }
    }
    Ok(response)
}
