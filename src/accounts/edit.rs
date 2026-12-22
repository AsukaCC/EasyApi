use super::{
    Error, Result, Store, account_id, crypto, dto, header_overrides, list, record_change, weekly,
};
use crate::{auth::scoped::AdminCredential, proxies};
use axum::{
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use serde_json::{Map, Value};

pub(super) mod scoped;

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    #[serde(rename = "type")]
    kind: Option<String>,
    credentials: Option<Map<String, Value>>,
    name: Option<String>,
    notes: Option<String>,
    extra: Option<Map<String, Value>>,
    concurrency: Option<i32>,
    priority: Option<i32>,
    status: Option<String>,
    load_factor: Option<i64>,
    expires_at: Option<i64>,
    subscription_renewal: Option<super::subscription_deadline::Renewal>,
    auto_pause_on_expired: Option<bool>,
    rate_multiplier: Option<serde_json::Number>,
    upstream_billing_probe_enabled: Option<bool>,
    upstream_billing_rate_sync_enabled: Option<bool>,
    #[serde(skip)]
    require_probe_account: bool,
    #[serde(skip)]
    scoped_patch: bool,
    #[serde(skip)]
    schedulable: Option<bool>,
    group_ids: Option<Vec<String>>,
    #[serde(default, deserialize_with = "proxy_field")]
    proxy_id: Option<Option<String>>,
}

fn proxy_field<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(input).map(Some)
}

#[derive(sqlx::FromRow)]
struct Current {
    concurrency: i64,
    envelope: Vec<u8>,
    platform: String,
    kind: String,
    spark_parent: Option<String>,
    expires_at: Option<i64>,
}

fn replace_editor_fields(
    private: &mut dto::PrivateFields,
    mut incoming: Map<String, Value>,
    current: &Current,
) -> Result<()> {
    use super::header_overrides::{ENABLED, MAPPING};
    let headers = header_overrides::eligible(&current.platform, &current.kind);
    let models = dto::editor_model_fields(&current.platform, &current.kind);
    use super::cloud_editor::CloudEditor;
    let editor = CloudEditor::for_account(&current.platform, &current.kind);
    let bedrock = editor == Some(CloudEditor::Bedrock);
    let cloud_key = match editor {
        Some(CloudEditor::Bedrock) => {
            private.credentials.get("auth_mode").and_then(Value::as_str) == Some("apikey")
        }
        Some(CloudEditor::Vertex) if current.platform == "gemini" => {
            private
                .credentials
                .get("auth_mode")
                .and_then(Value::as_str)
                .map(str::trim)
                == Some("apikey")
        }
        _ => false,
    };
    let openai_key = current.platform == "openai" && current.kind == "apikey";
    let cn_fields = super::cn_protocol::editor_fields(&current.platform, &current.kind);
    let threshold = super::scheduling_threshold::editable(&current.platform);
    header_overrides::normalize(&mut incoming).map_err(|msg| {
        Error::ProxyFailure(StatusCode::BAD_REQUEST, "INVALID_HEADER_OVERRIDE", msg)
    })?;
    for (key, value) in &incoming {
        let valid = if current.platform == "openai" && key == super::model_forwarding::FIELD
            || headers && matches!(key.as_str(), ENABLED | MAPPING)
        {
            true
        } else if threshold && key == super::scheduling_threshold::OVERRIDE {
            super::scheduling_threshold::visible_override(value)
        } else if cn_fields.contains(&key.as_str()) {
            value.is_string()
        } else if openai_key && key == dto::OPENAI_CAPABILITIES {
            dto::capability_config(value)
        } else if let Some(valid) = dto::editor_policy_field(&current.kind, key, value) {
            valid
        } else if let Some(valid) = editor.and_then(|e| e.field(key, value)) {
            valid
        } else if models.contains(&key.as_str()) {
            dto::model_map(value)
        } else if dto::PUBLIC_CREDENTIAL_FIELDS.contains(&key.as_str()) {
            value.is_string() || value.is_boolean() || value.is_number()
        } else if current.kind == "oauth"
            && matches!(key.as_str(), "access_token" | "refresh_token" | "id_token")
            || (cloud_key || matches!(current.kind.as_str(), "apikey" | "upstream"))
                && key == "api_key"
            || bedrock
                && !cloud_key
                && matches!(key.as_str(), "aws_secret_access_key" | "aws_session_token")
        {
            value.is_string()
        } else {
            return Err(Error::Bad("Unsupported account credentials update"));
        };
        if !valid {
            return Err(Error::Bad("Invalid account credential field"));
        }
    }
    // Only fields exposed in the editor can be removed by omission on a full-object PUT.
    private.credentials.retain(|key, value| {
        !(dto::PUBLIC_CREDENTIAL_FIELDS.contains(&key.as_str())
            && (value.is_number() || value.is_string() || value.is_boolean())
            || threshold
                && key == super::scheduling_threshold::OVERRIDE
                && super::scheduling_threshold::visible_override(value)
            || dto::editor_policy_field(&current.kind, key, value) == Some(true)
            || editor.and_then(|e| e.field(key, value)) == Some(true)
            || models.contains(&key.as_str()) && dto::model_map(value)
            || current.platform == "openai"
                && key == super::model_forwarding::FIELD
                && dto::model_map(value)
            || openai_key && key == dto::OPENAI_CAPABILITIES && dto::capability_config(value)
            || cn_fields.contains(&key.as_str()) && value.is_string()
            || headers && matches!(key.as_str(), ENABLED | MAPPING))
    });
    private.credentials.extend(incoming);
    Ok(())
}

fn invalidate_billing_probe(extra: &mut dto::Object, platform: &str, kind: &str) {
    extra.remove("upstream_billing_probe");
    if !super::billing_probe::eligible(platform, kind) {
        extra.remove("upstream_billing_probe_enabled");
        extra.remove("upstream_billing_rate_sync_enabled");
    }
}

fn billing_settings(
    current: &Current,
    private: &mut dto::PrivateFields,
    input: &mut Input,
) -> Result<()> {
    const PROBE: &str = "upstream_billing_probe_enabled";
    const SYNC: &str = "upstream_billing_rate_sync_enabled";
    let mut probe = input.upstream_billing_probe_enabled;
    let mut sync = input.upstream_billing_rate_sync_enabled;
    if let Some(extra) = &mut input.extra {
        if let Some(value) = extra.remove(PROBE) {
            let enabled = value.as_bool().ok_or(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "INVALID_UPSTREAM_BILLING_PROBE_ENABLED",
                "upstream_billing_probe_enabled must be a boolean",
            ))?;
            if probe.is_some_and(|p| p != enabled) {
                return Err(Error::ProxyFailure(
                    StatusCode::BAD_REQUEST,
                    "CONFLICTING_UPSTREAM_BILLING_PROBE_ENABLED",
                    "conflicting upstream_billing_probe_enabled values",
                ));
            }
            probe = Some(enabled);
        }
        extra.remove(SYNC);
        extra.remove("upstream_billing_probe");
    }
    if sync == Some(true) {
        if probe == Some(false) {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "UPSTREAM_BILLING_RATE_SYNC_REQUIRES_PROBE",
                "upstream billing rate sync requires upstream billing probe",
            ));
        }
        probe = Some(true);
    }
    if probe == Some(false) {
        sync = Some(false);
    }
    if (probe == Some(true) || input.require_probe_account)
        && !super::billing_probe::eligible(&current.platform, &current.kind)
    {
        return Err(Error::ProxyFailure(
            StatusCode::BAD_REQUEST,
            "UPSTREAM_BILLING_PROBE_ACCOUNT_INVALID",
            "account is not an API key account",
        ));
    }
    for (key, enabled) in [(PROBE, probe), (SYNC, sync)] {
        if let Some(enabled) = enabled {
            private
                .extra
                .get_or_insert_with(Map::new)
                .insert(key.into(), enabled.into());
        }
    }
    Ok(())
}

pub(super) async fn set_proxy(
    db: &mut sqlx::SqliteConnection,
    store: &Store,
    id: &str,
    raw: Option<&str>,
    platform: &str,
    kind: &str,
    private: &mut dto::PrivateFields,
) -> Result<()> {
    let proxy = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            proxies::database_uuid(s)
                .map(|id| id.to_string())
                .ok_or(Error::Bad("Invalid proxy ID"))
        })
        .transpose()?;
    if let Some(proxy_id) = &proxy {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM current_upstream_proxies WHERE id=?)")
                .bind(proxy_id)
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
    let changed =
        sqlx::query("UPDATE upstream_accounts SET proxy_id=? WHERE id=? AND proxy_id IS NOT ?")
            .bind(&proxy)
            .bind(id)
            .bind(&proxy)
            .execute(&mut *db)
            .await?;
    if changed.rows_affected() != 0
        && let Some(extra) = private.extra.as_mut()
    {
        invalidate_billing_probe(extra, platform, kind);
    }
    super::proxy_fallback::propagate_shadow_proxy(db, store, id, proxy.as_deref()).await?;
    Ok(())
}

async fn update(
    store: &Store,
    mut tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
    mut input: Input,
) -> Result<Value> {
    let current:Current=sqlx::query_as("SELECT d.envelope,d.concurrency,d.expires_at,a.platform,a.account_type AS kind,
        CASE WHEN a.quota_dimension='spark' THEN a.parent_account_id END AS spark_parent FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL")
        .bind(id).fetch_optional(&mut *tx).await?.ok_or(Error::AccountNotFound)?;
    let mut private = crypto::open(&store.1, id, &current.envelope)?;
    if current.platform == "openai" && current.kind == "apikey" {
        if input.require_probe_account {
            return Err(Error::Bad("Automatic billing probes are unavailable for API keys"));
        }
        if let Some(credentials) = &mut input.credentials {
            super::retired_fields::api_credentials(credentials);
        }
        if let Some(extra) = &mut input.extra {
            super::retired_fields::api_extra(extra);
        }
        input.auto_pause_on_expired = Some(false);
        input.upstream_billing_probe_enabled = None;
        input.upstream_billing_rate_sync_enabled = None;
    }
    if current.spark_parent.is_some()
        && (input.subscription_renewal.is_some() || input.expires_at.is_some())
    {
        return Err(Error::Bad("Renew the parent account subscription"));
    }
    if let Some(renewal) = &input.subscription_renewal {
        input.expires_at = Some(renewal.resolve(current.expires_at)?);
    }
    use super::opencode::usage;
    if input
        .kind
        .as_deref()
        .is_some_and(|kind| !kind.is_empty() && kind != current.kind)
    {
        if current.spark_parent.is_some() {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "SPARK_SHADOW_IMMUTABLE_TYPE",
                "spark shadow account type cannot be changed; it must remain an OpenAI OAuth shadow",
            ));
        }
        let has_shadow:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM managed_upstream_accounts WHERE parent_account_id=? AND quota_dimension='spark' AND deleted_at IS NULL)").bind(id).fetch_one(&mut *tx).await?;
        if has_shadow {
            return Err(Error::ProxyFailure(
                StatusCode::BAD_REQUEST,
                "SPARK_SHADOW_PARENT_IMMUTABLE_TYPE",
                "cannot change account type while it has a spark shadow; delete the shadow first",
            ));
        }
        return Err(Error::Bad("Unsupported account type change"));
    }
    let mut update_tier = false;
    let previous_base = private.credentials.get("base_url").cloned();
    let credentials_changed = input
        .credentials
        .as_ref()
        .is_some_and(|values| !values.is_empty());
    if let Some(mut credentials) = input.credentials.take() {
        super::model_forwarding::normalize(&current.platform, &mut credentials)
            .map_err(super::model_forwarding::account_error)?;
        if current.spark_parent.is_some() {
            if credentials
                .keys()
                .any(|key| !super::shadow::MODEL_FIELDS.contains(&key.as_str()))
            {
                return Err(Error::ProxyFailure(
                    StatusCode::BAD_REQUEST,
                    "SPARK_SHADOW_NO_CREDENTIALS",
                    "spark shadow accounts do not hold auth credentials; only model mapping can be configured on the shadow account",
                ));
            }
            credentials.retain(|_, value| !value.is_null());
            let tag = crypto::tag(
                &store.1,
                b"credentials",
                &serde_json::to_vec(&credentials).map_err(|_| Error::Storage)?,
            );
            sqlx::query("UPDATE upstream_account_data SET credential_tag=? WHERE account_id=?")
                .bind(tag)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            private.credentials = credentials;
        } else if !credentials.is_empty() {
            // Compare the fields the pinned service uses for the funding probe after
            // applying the full editor or the resource-scoped patch.
            let probe_fields = [
                "api_key",
                "base_url",
                header_overrides::ENABLED,
                header_overrides::MAPPING,
            ];
            let prior_probe = probe_fields.map(|key| private.credentials.get(key).cloned());
            if input.scoped_patch {
                update_tier = credentials.contains_key("plan_type");
                private.credentials.extend(credentials);
                header_overrides::normalize(&mut private.credentials).map_err(Error::Bad)?;
                dto::sanitize_credentials(&mut private.credentials);
            } else {
                let login = super::login_records::take(&mut credentials)?;
                if !credentials.is_empty() {
                    replace_editor_fields(&mut private, credentials, &current)?;
                    update_tier = true;
                }
                private.credentials.extend(login);
            }
            if probe_fields
                .into_iter()
                .zip(&prior_probe)
                .any(|(key, old)| private.credentials.get(key) != old.as_ref())
                && let Some(extra) = private.extra.as_mut()
            {
                invalidate_billing_probe(extra, &current.platform, &current.kind);
            }
            let tag = crypto::credential_tag(
                &store.1,
                &current.platform,
                &current.kind,
                &private.credentials,
            )?;
            sqlx::query("UPDATE upstream_account_data SET credential_tag=? WHERE account_id=?")
                .bind(tag)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    billing_settings(&current, &mut private, &mut input)?;
    let status = input.status.as_deref().filter(|s| !s.is_empty());
    if status.is_some_and(|s| !matches!(s, "active" | "inactive" | "error")) {
        return Err(Error::Bad("invalid account status"));
    }
    if input.load_factor.is_some_and(|v| v > 10000) {
        return Err(Error::Bad("load_factor must be <= 10000"));
    }
    let mut concurrency = input
        .concurrency
        .map(i64::from)
        .unwrap_or(current.concurrency);
    if input.concurrency.is_some() && current.platform == "grok" && current.kind == "oauth" {
        concurrency = concurrency.max(1);
    }
    let rate = input.rate_multiplier.as_ref().map(|value| {
        let units=crate::groups::account_rate(value).ok_or(Error::Bad("invalid rate_multiplier precision or range"))?;
        if private.extra.as_ref().and_then(|m|m.get("upstream_billing_rate_sync_enabled")).and_then(Value::as_bool)==Some(true){
            return Err(Error::ProxyFailure(StatusCode::CONFLICT,"UPSTREAM_BILLING_RATE_SYNC_CONFLICT","account rate multiplier cannot be changed while upstream billing rate sync is enabled"));
        }
        Ok(units)
    }).transpose()?;
    if let Some(groups) = &input.group_ids {
        super::bulk_groups::validate(&mut tx, groups).await?;
        super::bulk_groups::replace_on(&mut tx, id, groups).await?;
    }
    if current.platform == "openai"
        && current.kind == "apikey"
        && previous_base.as_ref() != private.credentials.get("base_url")
        && let Some(extra) = private.extra.as_mut()
    {
        extra.remove(super::bulk_openai::IGNORE_DEFAULT_TIER);
    }
    if let Some(extra) = input.extra {
        let mut extra = extra;
        if previous_base.is_some() && previous_base.as_ref() != private.credentials.get("base_url")
        {
            extra.remove(super::bulk_openai::IGNORE_DEFAULT_TIER);
        }
        super::bulk_openai::validate_tier(
            &current.platform,
            &current.kind,
            &private.credentials,
            &extra,
        )?;
        super::openai_quota::options::merge(
            &current.platform,
            &current.kind,
            current.spark_parent.is_some(),
            private.extra.get_or_insert_with(Map::new),
            &mut extra,
        )?;
        super::retired_fields::discard(&mut extra);
        extra.remove("codex_fingerprint_seed");
        if current.platform == "antigravity" {
            super::overages::edit(private.extra.get_or_insert_with(Map::new), &mut extra)?;
        }
        // Retired usage data is backup-only. Never accept it from an editor
        // or rewrite existing snapshots when the OpenAI account changes.
        super::ollama::clear(&mut extra);
        extra.remove(usage::AUTO);
        extra.remove(usage::SNAPSHOT);
        if current.kind == "apikey" {
            super::anthropic_apikey::edit(
                &current.platform,
                private.extra.get_or_insert_with(Map::new),
                &mut extra,
            );
        }
        if current.platform == "anthropic"
            && matches!(current.kind.as_str(), "oauth" | "setup-token")
        {
            super::capacity::edit(private.extra.get_or_insert_with(Map::new), &mut extra);
        }
        super::quota::edit(
            private.extra.get_or_insert_with(Map::new),
            &mut extra,
            std::time::SystemTime::now().into(),
        )?;
        if current.platform == "openai" && current.kind != "apikey" {
            use super::bulk_openai::{LONG_CONTEXT, billing_flag, propagate};
            let requested = extra
                .remove(LONG_CONTEXT)
                .as_ref()
                .map(billing_flag)
                .transpose()?;
            let saved = private.extra.get_or_insert_with(Map::new);
            let enabled = if let Some(parent) = &current.spark_parent {
                let envelope: Vec<u8> = sqlx::query_scalar(
                    "SELECT envelope FROM upstream_account_data WHERE account_id=?",
                )
                .bind(parent)
                .fetch_one(&mut *tx)
                .await?;
                crypto::open(&store.1, parent, &envelope)?
                    .extra
                    .as_ref()
                    .and_then(|m| m.get(LONG_CONTEXT))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            } else {
                let enabled = requested
                    .or_else(|| saved.get(LONG_CONTEXT).and_then(Value::as_bool))
                    .unwrap_or(false);
                if saved.get(LONG_CONTEXT).and_then(Value::as_bool) != Some(enabled) {
                    propagate(&mut tx, &store.1, id, enabled).await?;
                }
                enabled
            };
            saved.insert(LONG_CONTEXT.into(), enabled.into());
        }
        let header = extra.remove(dto::REQUEST_ID_HEADER);
        if current.platform == "openai"
            && matches!(current.kind.as_str(), "apikey" | "oauth" | "setup-token")
        {
            super::openai_ws::edit(
                &current.kind,
                private.extra.get_or_insert_with(Map::new),
                &mut extra,
            )?;
        }
        if current.platform == "grok" {
            super::grok_editor::apply(&mut private, &current.kind, &mut extra);
        }
        if current.platform == "grok" && extra.contains_key(super::grok_media::KEY) {
            super::grok_media::normalize(&current.platform, &mut extra)
                .map_err(super::grok_media::invalid)?;
            super::grok_media::set_override(
                &mut private,
                extra
                    .remove(super::grok_media::KEY)
                    .and_then(|value| value.as_bool()),
            );
        }
        // The editor may echo fields it obtained in the redacted detail response.
        if extra
            .iter()
            .any(|(k, v)| private.extra.as_ref().and_then(|m| m.get(k)) != Some(v))
        {
            return Err(Error::Bad("Unsupported account extra update"));
        }
        let configured = header
            .as_ref()
            .map(dto::request_id_header)
            .transpose()
            .map_err(|message| {
                Error::ProxyFailure(
                    StatusCode::BAD_REQUEST,
                    "INVALID_UPSTREAM_REQUEST_ID_HEADER",
                    message,
                )
            })?
            .flatten();
        if let Some(name) = configured {
            private
                .extra
                .get_or_insert_with(Map::new)
                .insert(dto::REQUEST_ID_HEADER.into(), name.into());
        } else if let Some(existing) = private.extra.as_mut() {
            existing.remove(dto::REQUEST_ID_HEADER);
        }
    }
    if let Some(raw) = input.proxy_id.filter(|_| current.spark_parent.is_none()) {
        set_proxy(
            &mut tx,
            store,
            id,
            raw.as_deref(),
            &current.platform,
            &current.kind,
            &mut private,
        )
        .await?;
    }
    if let Some(notes) = input.notes {
        private.notes = Some(notes.trim().to_owned()).filter(|s| !s.is_empty());
    }
    if let Some(name) = input.name.filter(|s| !s.is_empty()) {
        if !dto::valid_new_name(&name) {
            return Err(Error::Bad("invalid account name"));
        }
        sqlx::query("UPDATE upstream_accounts SET name=? WHERE id=?")
            .bind(name)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if credentials_changed && !input.scoped_patch {
        super::cn_protocol::set_support(&current.platform, &current.kind, &mut private);
    }
    let sealed = crypto::seal(&store.1, id, &private)?;
    let (stamp, saved_status): (String, String) = sqlx::query_as(
        "UPDATE upstream_account_data SET envelope=?1,
        concurrency=?2,priority=coalesce(?3,priority),status=coalesce(?4,status),
        load_factor=CASE WHEN ?5<=0 THEN NULL ELSE coalesce(?5,load_factor) END,
        expires_at=CASE WHEN ?6<=0 THEN NULL ELSE coalesce(?6,expires_at) END,
        auto_pause=coalesce(?7,auto_pause),rate_units=coalesce(?8,rate_units),schedulable=coalesce(?10,schedulable),
        updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?9 RETURNING updated_at,status",
    )
    .bind(sealed)
    .bind(concurrency)
    .bind(input.priority)
    .bind(status)
    .bind(input.load_factor)
    .bind(input.expires_at)
    .bind(input.auto_pause_on_expired)
    .bind(rate)
    .bind(id)
    .bind(input.schedulable)
    .fetch_one(&mut *tx)
    .await?;
    if update_tier {
        let tier = super::tiers::resolve(&current.platform, &private, &stamp);
        super::tiers::save(&mut tx, id, &tier).await?;
    }
    weekly::save(&mut tx, id, private.extra.as_ref(), &stamp).await?;
    record_change(&mut tx, id).await?;
    let result = if input.scoped_patch {
        serde_json::json!({"id":id,"status":saved_status})
    } else {
        list::detail(&mut tx, store, id).await?
    };
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> axum::response::Result<Response> {
    let (tx, policy) = super::write_access(
        &store,
        &actor,
        crate::auth::scoped::ScopedPermission::AccountEdit,
    )
    .await?;
    if let Some(policy) = policy {
        let bytes = proxies::body_bytes(body)?;
        let fields = scoped::fields(&bytes)?;
        let patch = scoped::Patch::parse(&fields).map_err(scoped::public_error)?;
        let result = patch
            .apply(&store, tx, &raw, &[&policy])
            .await
            .map_err(scoped::public_error)?;
        return Ok(proxies::success(result));
    }
    let id = account_id(&raw)?;
    let input = serde_json::from_slice(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid or unsupported account update fields"))?;
    Ok(proxies::success(update(&store, tx, &id, input).await?))
}

pub(super) async fn toggle_probe(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    body: std::result::Result<Bytes, BytesRejection>,
) -> axum::response::Result<Response> {
    #[derive(Deserialize)]
    struct Toggle {
        enabled: bool,
    }
    let (tx, _) = super::write_access(&store, &actor, super::ScopedPermission::FullAccess).await?;
    let id = account_id(&raw)?;
    let toggle: Toggle = serde_json::from_slice(&proxies::body_bytes(body)?)
        .map_err(|_| Error::Bad("Invalid request: enabled must be a boolean"))?;
    update(
        &store,
        tx,
        &id,
        Input {
            upstream_billing_probe_enabled: Some(toggle.enabled),
            require_probe_account: true,
            ..Default::default()
        },
    )
    .await?;
    Ok(proxies::success(
        serde_json::json!({"account_id":id,"enabled":toggle.enabled}),
    ))
}
