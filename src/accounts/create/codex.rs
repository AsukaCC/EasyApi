//! Import administrator-provided Codex session files using the original account dialog.
mod format;
mod identity;
mod item;
mod scoped;
mod write;
use super::Input;
use crate::{
    Store,
    accounts::{Error, Result, dto::Object},
    auth::scoped::{AdminCredential, ScopedPermission},
    proxies,
};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::{HeaderMap, HeaderValue},
    response::Response,
};
use chrono::{DateTime, Utc};
use identity::{Identity, Index};
use item::Item;
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value, json};
use sqlx::{Connection, SqliteConnection};
use std::{collections::HashMap, time::SystemTime};

#[derive(Default, Deserialize, Serialize)]
struct Request {
    content: Option<String>,
    contents: Option<Vec<Option<String>>>,
    name: Option<String>,
    notes: Option<String>,
    group_ids: Option<Vec<String>>,
    proxy_id: Option<String>,
    concurrency: Option<i32>,
    priority: Option<i32>,
    rate_multiplier: Option<Number>,
    load_factor: Option<i32>,
    expires_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subscription_deadline_at: Option<i64>,
    auto_pause_on_expired: Option<bool>,
    credential_extras: Option<Object>,
    extra: Option<Object>,
    update_existing: Option<bool>,
    skip_default_group_bind: Option<bool>,
}
impl Request {
    fn validate(&self) -> Result<()> {
        super::codex_options::validate(
            self.extra.as_ref(),
            self.concurrency,
            self.priority,
            self.rate_multiplier.as_ref(),
            self.load_factor,
        )
    }
    fn account(&self, name: String, item: Item) -> Input {
        let mut credentials = item.credentials;
        super::codex_options::merge_extras(&mut credentials, self.credential_extras.as_ref());
        let mut extra = self.extra.clone().unwrap_or_default();
        extra.extend(item.extra);
        extra.remove(crate::accounts::opencode::usage::AUTO);
        extra.remove(crate::accounts::opencode::usage::SNAPSHOT);
        Input {
            name,
            platform: "openai".into(),
            kind: "oauth".into(),
            credentials,
            extra: Some(extra),
            notes: self.notes.clone(),
            group_ids: self.group_ids.clone(),
            proxy_id: self.proxy_id.clone(),
            concurrency: self.concurrency.unwrap_or(3),
            priority: self.priority.unwrap_or(50),
            rate_multiplier: self.rate_multiplier.clone(),
            load_factor: self.load_factor,
            expires_at: self.expires_at,
            subscription_deadline_at: self.subscription_deadline_at,
            auto_pause_on_expired: item.pause,
            upstream_billing_probe_enabled: None,
        }
    }
}

#[derive(Default, Serialize)]
struct Report {
    total: usize,
    created: usize,
    updated: usize,
    skipped: usize,
    failed: usize,
    items: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    errors: Vec<Value>,
}
impl Report {
    fn message(index: usize, name: &str, message: &str) -> Value {
        let mut value = json!({"index":index,"message":message});
        if !name.is_empty() {
            value["name"] = name.into();
        }
        value
    }
    fn fail(&mut self, index: usize, name: &str, message: &str) {
        let mut row = Self::message(index, name, message);
        self.errors.push(row.clone());
        row["action"] = "failed".into();
        self.items.push(row);
        self.failed += 1;
    }
}

async fn import(
    store: &Store,
    db: &mut SqliteConnection,
    request: &Request,
    entries: Vec<Value>,
    access: Option<&scoped::Access>,
) -> Result<(Value, Vec<String>)> {
    let update_existing = request.update_existing.unwrap_or(true);
    let mut index = if update_existing {
        if let Some(access) = access {
            Index::load_visible(store, db, &access.policy).await?
        } else {
            Index::load(store, db).await?
        }
    } else {
        Index::default()
    };
    let mut seen = HashMap::new();
    let mut created = Vec::new();
    let total = entries.len();
    let mut report = Report {
        total,
        ..Default::default()
    };
    for (offset, raw) in entries.into_iter().enumerate() {
        let n = offset + 1;
        let now = DateTime::<Utc>::from(SystemTime::now());
        let mut item = match Item::parse(
            raw,
            n,
            now,
            request.expires_at,
            request.auto_pause_on_expired,
        ) {
            Ok(item) => item,
            Err(error) => {
                report.fail(
                    n,
                    "",
                    if access.is_some() {
                        "请求参数无效"
                    } else {
                        &error
                    },
                );
                continue;
            }
        };
        let name = match request
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(base) if total > 1 => format!("{base} #{n}"),
            Some(base) => base.into(),
            None => item.name.clone(),
        };
        let public_name = if access.is_some() { "" } else { &name };
        if let Err(error) = item.resolve_expiry(now) {
            report.fail(
                n,
                public_name,
                if access.is_some() {
                    "请求参数无效"
                } else {
                    &error
                },
            );
            continue;
        }
        let warnings: Vec<_> = item
            .warnings
            .iter()
            .map(|w| Report::message(n, public_name, w))
            .collect();
        if access.is_none() {
            report.warnings.extend_from_slice(&warnings);
        }
        let identity = Identity::incoming(&item);
        if let Some(previous) = identity.seen(&mut seen, n) {
            let msg = if access.is_some() {
                "同批次重复导入项".into()
            } else {
                format!("与第 {previous} 条导入项重复，已跳过")
            };
            let mut row = Report::message(n, public_name, &msg);
            if access.is_none() {
                report.warnings.push(row.clone());
            }
            row["action"] = "skipped".into();
            report.items.push(row);
            report.skipped += 1;
            continue;
        }
        let matched = index.find(&identity, access.is_some());
        let mut input = request.account(name.clone(), item);
        let mut tx = db.begin().await?;
        let visible = if let Some(access) = access {
            match access
                .prepare(&mut tx, matched.map(|(id, _)| id), request, &mut input)
                .await
            {
                Ok(visible) => visible,
                Err(e) => {
                    tx.rollback().await?;
                    report.fail(n, "", scoped::message(&e));
                    continue;
                }
            }
        } else {
            true
        };
        let action = if matched.is_some() {
            "updated"
        } else {
            "created"
        };
        let result = if let Some((id, backfill)) = matched {
            if backfill && access.is_none() {
                report.warnings.push(Report::message(n,&name,"已有账号未记录 chatgpt_user_id，已按共享的 chatgpt_account_id 匹配并回填，请确认两者属于同一用户"));
            }
            write::update(store, &mut tx, id, request, input).await
        } else {
            let saved = Identity::stored(&input.credentials);
            input
                .insert(
                    &mut tx,
                    store,
                    access.is_some() || request.skip_default_group_bind.unwrap_or(false),
                )
                .await
                .and_then(|v| {
                    Ok((
                        v["id"].as_str().ok_or(Error::Storage)?.to_owned(),
                        saved,
                        false,
                    ))
                })
        };
        match result {
            Ok((id, stored, preserved)) => {
                tx.commit().await?;
                if preserved && access.is_none() {
                    report.warnings.push(Report::message(
                        n,
                        &name,
                        "已有账号包含 refresh_token，本次 accessToken-only 导入已保留自动续期凭据",
                    ));
                }
                if matched.is_some() {
                    report.updated += 1;
                } else {
                    report.created += 1;
                    created.push(id.clone());
                }
                let mut row = json!({"index":n,"action":action,"account_id":id});
                if access.is_some() {
                    report.warnings.extend(warnings);
                } else {
                    row["name"] = name.into();
                }
                report.items.push(row);
                if update_existing {
                    index.add(id, if visible { stored } else { Identity::default() });
                }
            }
            Err(error) => {
                tx.rollback().await?;
                let message = if access.is_some() {
                    scoped::message(&error)
                } else {
                    match error {
                        Error::Bad(s) | Error::ProxyFailure(_, _, s) => s,
                        _ => "账号写入失败",
                    }
                };
                report.fail(n, public_name, message);
            }
        }
    }
    Ok((
        serde_json::to_value(report).map_err(|_| Error::Storage)?,
        created,
    ))
}

pub(in crate::accounts) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    headers: HeaderMap,
    body: std::result::Result<Bytes, BytesRejection>,
) -> axum::response::Result<Response> {
    let bytes = proxies::body_bytes(body)?;
    let key = proxies::create_key(&headers)?;
    let input = serde_json::from_slice::<Option<Request>>(&bytes)
        .map_err(|_| Error::Bad("Invalid request"))?
        .unwrap_or_default();
    let entries = format::entries(
        input
            .content
            .as_deref()
            .into_iter()
            .chain(input.contents.iter().flatten().filter_map(Option::as_deref)),
    );
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let (owner, scope, access) = match &actor {
        AdminCredential::Unrestricted(_) => {
            let owner = actor
                .actor_on(&mut tx, ScopedPermission::FullAccess)
                .await?;
            (owner.clone(), owner, None)
        }
        AdminCredential::Key(key) => {
            let (owner, policy) = key.verified_policy(&mut tx).await?;
            ScopedPermission::CodexSessionImport.authorize_policy(&policy)?;
            if policy.full_access {
                (owner.clone(), owner, None)
            } else {
                let scope = key.receipt_scope(&policy)?;
                let options: scoped::Options =
                    serde_json::from_slice(&bytes).map_err(|_| Error::Bad("导入请求格式无效"))?;
                options.validate(&input)?;
                (owner, scope, Some(scoped::Access { policy, options }))
            }
        }
    };
    if !crate::admin_compliance::accepted_on(&mut tx, &owner)
        .await
        .map_err(Error::from)?
    {
        return Err(crate::admin_compliance::locked().into());
    }
    input.validate()?;
    let entries = entries.map_err(|e| {
        if access.is_some() {
            Error::Bad("请输入有效的 accessToken 或 Codex session JSON")
        } else {
            Error::CodexImportFormat(e)
        }
    })?;
    if entries.is_empty() {
        return Err(Error::Bad(if access.is_some() {
            "请输入有效的 accessToken 或 Codex session JSON"
        } else {
            "请输入 accessToken 或 Codex session JSON"
        })
        .into());
    }
    let fingerprint = if let Some(access) = &access {
        serde_json::to_string(&(&input, &access.options))
    } else {
        serde_json::to_string(&input)
    }
    .map_err(|_| Error::Storage)?;
    let (reply, created) = proxies::create_once_on(
        &store,
        tx,
        &scope,
        key,
        if access.is_some() {
            proxies::Creation::ScopedCodexImport
        } else {
            proxies::Creation::CodexImport
        },
        &fingerprint,
        async |db| import(&store, db, &input, entries, access.as_ref()).await,
    )
    .await?;
    let mut response = proxies::success(reply);
    if let Some(ids) = created {
        let privacy_scope = access.map(|_| crate::accounts::privacy::CreationScope {
            fingerprint: scope,
            platform: "openai".into(),
            permissions: [
                "accounts.create",
                "accounts.credentials",
                "accounts.schedule",
            ]
            .into(),
        });
        crate::accounts::privacy::after_create(store, actor, ids, privacy_scope);
    } else {
        response
            .headers_mut()
            .insert("x-idempotency-replayed", HeaderValue::from_static("true"));
    }
    Ok(response)
}
