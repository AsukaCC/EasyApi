use super::{Account, AccountLists, Error, Store, authorize, existing_ids, remote, request, write};
use crate::{auth::scoped::AdminCredential, proxies};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    response::{Response, Result as WebResult},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::Connection;
use std::collections::HashSet;

#[derive(Deserialize)]
struct Input {
    #[serde(flatten)]
    login: remote::Input,
    sync_proxies: Option<bool>,
    selected_account_ids: Option<HashSet<String>>,
}
impl AsRef<remote::Input> for Input {
    fn as_ref(&self) -> &remote::Input {
        &self.login
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Incoming {
    #[serde(flatten)]
    pub meta: Account,
    #[serde(deserialize_with = "proxies::null_default")]
    pub credentials: Map<String, Value>,
    #[serde(deserialize_with = "proxies::null_default")]
    pub extra: Map<String, Value>,
    pub proxy: Option<proxies::Proxy>,
    pub priority: Option<i32>,
    pub is_active: Option<bool>,
    pub schedulable: Option<bool>,
    pub max_concurrent_tasks: Option<i32>,
    pub status: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    Claude,
    Console,
    OpenAi,
    Responses,
}

impl Source {
    pub fn target(self, auth: Option<&str>) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Self::Claude => match auth.unwrap_or("").trim() {
                "" | "oauth" => ("anthropic", "oauth"),
                "setup-token" => ("anthropic", "setup-token"),
                _ => return None,
            },
            Self::Console => ("anthropic", "apikey"),
            Self::OpenAi => ("openai", "oauth"),
            Self::Responses => ("openai", "apikey"),
        })
    }
}

impl Incoming {
    pub fn normalize(&mut self, source: Source, stamp: &str) -> Result<(), &'static str> {
        let api_key = matches!(source, Source::Console | Source::Responses);
        let key = if api_key { "api_key" } else { "access_token" };
        if self
            .credentials
            .get(key)
            .and_then(Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
        {
            return Err(if api_key {
                "missing api_key"
            } else {
                "missing access_token"
            });
        }
        if source == Source::Console {
            self.extra.clear();
        }
        if source == Source::Responses
            && self
                .credentials
                .get("base_url")
                .and_then(Value::as_str)
                .is_none_or(|s| s.trim().is_empty())
        {
            self.credentials
                .insert("base_url".into(), "https://api.openai.com".into());
        }
        if matches!(source, Source::Claude | Source::Responses)
            && let Some(base) = self
                .credentials
                .get("base_url")
                .and_then(Value::as_str)
                .and_then(|s| s.trim().strip_suffix("/v1"))
        {
            self.credentials
                .insert("base_url".into(), base.to_owned().into());
        }
        if !api_key
            && let Some(stamp) = self
                .credentials
                .get("expires_at")
                .and_then(Value::as_str)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        {
            self.credentials
                .insert("expires_at".into(), stamp.timestamp().into());
        }
        if source == Source::Claude {
            for key in ["org_uuid", "account_uuid"] {
                if let Some(v) = self.credentials.get(key) {
                    self.extra.insert(key.into(), v.clone());
                }
            }
        }
        self.credentials.retain(|_, v| !v.is_null());
        if source == Source::Claude {
            self.credentials
                .entry("intercept_warmup_requests")
                .or_insert(false.into());
        }
        if source == Source::OpenAi {
            if self
                .credentials
                .get("token_type")
                .and_then(Value::as_str)
                .is_none_or(|s| s.trim().is_empty())
            {
                self.credentials
                    .insert("token_type".into(), "Bearer".into());
            }
            if let Some(email) = self.extra.get("crs_email").cloned() {
                self.extra.insert("email".into(), email);
            }
        }
        self.extra.insert("crs_synced_at".into(), stamp.into());
        self.extra
            .insert("crs_account_id".into(), self.meta.id.clone().into());
        self.extra
            .insert("crs_kind".into(), self.meta.kind.clone().into());
        Ok(())
    }
}

pub(in crate::accounts) async fn confirm(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Result<Bytes, BytesRejection>,
) -> WebResult<Response> {
    let input: Input = request(&store, &actor, body).await?;
    let lists: AccountLists<Incoming> = remote::fetch(&store, &input.login)
        .await
        .map_err(|msg| Error::Crs("sync", msg))?;
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    authorize(&actor, &mut tx).await?;
    let (report, refresh) = apply(
        &store,
        &mut tx,
        lists,
        input.selected_account_ids.as_ref(),
        input.sync_proxies.unwrap_or(true),
    )
    .await?;
    tx.commit().await.map_err(Error::from)?;
    if !refresh.is_empty() {
        // Finish persisting rotated tokens even when the client closes the modal.
        let worker = tokio::spawn(async move {
            for (id, envelope) in refresh {
                let _ = crate::accounts::refresh::after_crs(&store, &actor, &id, &envelope).await;
            }
        });
        let _ = worker.await;
    }
    Ok(proxies::success(report))
}

pub(super) async fn apply(
    store: &Store,
    db: &mut sqlx::SqliteConnection,
    lists: AccountLists<Incoming>,
    selected: Option<&HashSet<String>>,
    sync_proxies: bool,
) -> super::Result<(Value, Vec<(String, Vec<u8>)>)> {
    let groups = [
        (Source::Claude, lists.claude_accounts),
        (Source::Console, lists.claude_console_accounts),
        (Source::OpenAi, lists.openai_oauth_accounts),
        (Source::Responses, lists.openai_responses_accounts),
    ];
    let mut seen = HashSet::new();
    let mut duplicate = HashSet::new();
    for (_, rows) in &groups {
        for row in rows {
            if !seen.insert(row.meta.id.clone()) {
                duplicate.insert(row.meta.id.clone());
            }
        }
    }
    let ids = existing_ids(store, db).await?;
    let stamp = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let mut items = Vec::new();
    let mut refresh = Vec::new();
    let mut counts = json!({"created":0,"updated":0,"failed":0,"skipped":0});
    for (source, rows) in groups {
        for mut row in rows {
            let mut item =
                json!({"crs_account_id":row.meta.id,"kind":row.meta.kind,"name":row.meta.name});
            let existing = ids.get(&row.meta.id);
            let target = source.target(row.meta.auth_type.as_deref());
            let (action, error) = if row.meta.id.trim().is_empty()
                || duplicate.contains(&row.meta.id)
                || existing.is_some_and(Option::is_none)
            {
                ("failed", Some("missing or ambiguous CRS account ID"))
            } else if target
                .is_some_and(|(platform, _)| !crate::accounts::managed_platform(platform))
            {
                ("skipped", Some("unsupported account platform"))
            } else if let Some((platform, kind)) = target {
                let local = existing.and_then(Option::as_deref);
                if let Err(message) = row.normalize(source, &stamp) {
                    ("failed", Some(message))
                } else if local.is_none() && selected.is_some_and(|ids| !ids.contains(&row.meta.id))
                {
                    ("skipped", Some("not selected"))
                } else {
                    let mut savepoint = db.begin().await.map_err(Error::from)?;
                    if !sync_proxies {
                        row.proxy = None;
                    }
                    match write::save(store, &mut savepoint, local, source, platform, kind, row)
                        .await
                    {
                        Ok((id, envelope)) => {
                            savepoint.commit().await.map_err(Error::from)?;
                            if kind == "oauth" {
                                refresh.push((id, envelope));
                            }
                            (
                                if local.is_some() {
                                    "updated"
                                } else {
                                    "created"
                                },
                                None,
                            )
                        }
                        Err(error) => {
                            savepoint.rollback().await.map_err(Error::from)?;
                            let message = match error {
                                Error::Bad(msg) | Error::ProxyFailure(_, _, msg) => msg,
                                _ => "account sync failed",
                            };
                            ("failed", Some(message))
                        }
                    }
                }
            } else {
                ("skipped", Some("unsupported authType"))
            };
            counts[action] = (counts[action].as_u64().unwrap_or(0) + 1).into();
            item["action"] = action.into();
            if let Some(error) = error {
                item["error"] = error.into();
            }
            items.push(item);
        }
    }
    counts["items"] = items.into();
    Ok((counts, refresh))
}
