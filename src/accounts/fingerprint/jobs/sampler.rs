//! One durable job owns its selected account. Provider requests and scoring run outside SQLite transactions.
use super::{
    Actor, Options, now, picker,
    state::{self, Account},
    wire::{Failure, Health, Progress, Protocol, Target},
};
use crate::{
    Store,
    accounts::{Error, Result},
    modeltrace,
    personal_keys::gateway::fingerprint::Sample,
    system_tests::Outcome,
};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration as Wait};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub(super) struct Job {
    store: Store,
    account: String,
    id: String,
    owner: String,
    credential_tag: Vec<u8>,
    parent: Option<String>,
    parent_tag: Option<Vec<u8>>,
    native: Option<Protocol>,
    proxy: Option<String>,
    options: Options,
    legacy: bool,
    expires: DateTime<Utc>,
}
pub(super) async fn claim(store: &Store, account_id: &str, job_id: &str) -> Result<Option<Job>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let at = now();
    let account = Account::load(&mut tx, store, account_id, at).await?;
    let mut snapshot = account.current();
    let native = account.native_protocol();
    let legacy = snapshot["sampling_mode"] == "single_conversation"
        && native.is_some()
        && snapshot["protocol"].as_str().unwrap_or_default().is_empty();
    if !account.can_sample()
        || snapshot["id"] != job_id
        || snapshot["status"] != "queued"
        || (!legacy && snapshot["sampling_mode"] != "independent")
        || !state::leased(&snapshot, at)?
        || account.reason(store, account_id, at).is_some()
    {
        return Ok(None);
    }
    let operator = super::super::operator(&snapshot).to_owned();
    if !super::super::authorized(&mut tx, &operator).await? {
        return Ok(None);
    }
    // Rebind an already queued, pre-upgrade task before its first upstream call.
    snapshot["operator_id"] = operator.clone().into();
    snapshot["user_id"] = crate::system_tests::ID.into();
    snapshot["system_test"] = true.into();
    snapshot
        .as_object_mut()
        .ok_or(Error::Storage)?
        .remove("api_key_id");
    let options = Options {
        model_id: field(&snapshot, "model"),
        protocol: field(&snapshot, "protocol"),
        reasoning_effort: field(&snapshot, "reasoning_effort"),
    };
    let expires = at + Duration::minutes(10);
    let job = Job {
        store: store.clone(),
        account: account_id.into(),
        id: job_id.into(),
        owner: operator,
        credential_tag: account.credential_tag().to_vec(),
        parent: account.parent().map(str::to_owned),
        parent_tag: account.parent_tag().map(<[u8]>::to_vec),
        native,
        proxy: account.proxy().map(str::to_owned),
        options,
        legacy,
        expires,
    };
    snapshot["status"] = "running".into();
    snapshot["queue_reason"] = "".into();
    snapshot["expires_at"] = json!(expires);
    account
        .save(&mut tx, store, account_id, &snapshot, true)
        .await?;
    tx.commit().await?;
    Ok(Some(job))
}

fn field(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_owned()
}

enum Stop {
    Replaced,
    Skipped(&'static str),
    Failed(&'static str),
}
impl From<Error> for Stop {
    fn from(_: Error) -> Self {
        Self::Failed("save_failed")
    }
}
impl From<sqlx::Error> for Stop {
    fn from(_: sqlx::Error) -> Self {
        Self::Failed("save_failed")
    }
}

impl Job {
    fn owns(&self, s: &Value) -> bool {
        s["id"] == self.id
            && s["user_id"] == crate::system_tests::ID
            && super::super::operator(s) == self.owner
            && s["model"] == self.options.model_id
            && matches!(s["status"].as_str(), Some("running" | "waiting"))
    }
    fn same_account(&self, account: &Account) -> bool {
        account.native_protocol() == self.native
            && account.credential_tag() == self.credential_tag
            && account.parent() == self.parent.as_deref()
            && account.parent_tag() == self.parent_tag.as_deref()
            && account.proxy() == self.proxy.as_deref()
    }
    async fn update(&self, edit: impl FnOnce(&mut Value)) -> std::result::Result<(), Stop> {
        let mut tx = self.store.0.begin_with("BEGIN IMMEDIATE").await?;
        let account = Account::load(&mut tx, &self.store, &self.account, now()).await?;
        let mut snapshot = account.current();
        if !self.owns(&snapshot) {
            return Err(Stop::Replaced);
        }
        let current_binding = self.same_account(&account);
        if current_binding {
            edit(&mut snapshot);
        } else {
            snapshot["finished_at"] = json!(now());
            snapshot["status"] = "failed".into();
            snapshot["queue_reason"] = "".into();
            snapshot["error"] = "preparation_failed".into();
        }
        account
            .save(&mut tx, &self.store, &self.account, &snapshot, true)
            .await?;
        tx.commit().await?;
        if current_binding {
            Ok(())
        } else {
            Err(Stop::Replaced)
        }
    }
    async fn health(&mut self, health: Health) -> std::result::Result<(), Stop> {
        if !health.changed() {
            return Ok(());
        }
        let mut tx = self.store.0.begin_with("BEGIN IMMEDIATE").await?;
        let account = Account::load(&mut tx, &self.store, &self.account, now()).await?;
        let mut next_tag = None;
        if self.owns(&account.current()) && self.same_account(&account) {
            next_tag = account
                .observe(&mut tx, &self.store, &self.account, health)
                .await?;
        }
        tx.commit().await?;
        if let Some(tag) = next_tag {
            self.credential_tag = tag;
        }
        Ok(())
    }
    async fn check_quota(&self) -> std::result::Result<(), Stop> {
        let mut db = self.store.0.acquire().await?;
        let account = Account::load(&mut db, &self.store, &self.account, now()).await?;
        if !self.owns(&account.current()) {
            return Err(Stop::Replaced);
        }
        if !self.same_account(&account) {
            return Err(Stop::Failed("preparation_failed"));
        }
        if account.exhausted(now()) {
            return Err(Stop::Skipped("quota_exhausted"));
        }
        Ok(())
    }
    async fn cancelled(&self) {
        loop {
            tokio::time::sleep(Wait::from_secs(1)).await;
            let Ok(mut db) = self.store.0.acquire().await else {
                continue;
            };
            match Account::load(&mut db, &self.store, &self.account, now()).await {
                Ok(account) if self.owns(&account.current()) => (),
                Err(Error::Storage) => (),
                _ => return,
            }
        }
    }
    pub async fn run(mut self, slots: Arc<Semaphore>, initial: OwnedSemaphorePermit) -> Result<()> {
        let result = self.collect(slots, initial).await;
        if matches!(result, Err(Stop::Replaced)) {
            return Ok(());
        }
        let end = self
            .update(|s| {
                s["finished_at"] = json!(now());
                s["queue_reason"] = "".into();
                match result {
                    Ok(scored) => {
                        s["status"] = "completed".into();
                        s["error"] = "".into();
                        s["result"] = json!(scored);
                    }
                    Err(Stop::Skipped(reason)) => {
                        s["status"] = "skipped".into();
                        s["error"] = reason.into();
                    }
                    Err(Stop::Failed(reason)) => {
                        s["status"] = "failed".into();
                        s["error"] = reason.into();
                    }
                    Err(Stop::Replaced) => unreachable!(),
                }
            })
            .await;
        if matches!(end, Err(Stop::Failed(_))) {
            return Err(Error::Storage);
        }
        Ok(())
    }
    async fn collect(
        &mut self,
        slots: Arc<Semaphore>,
        initial: OwnedSemaphorePermit,
    ) -> std::result::Result<modeltrace::Fingerprint, Stop> {
        let mut initial_catalog = if self.legacy {
            None
        } else {
            let actor = Actor::Running {
                store: &self.store,
                job: &self.id,
                owner: &self.owner,
            };
            let catalog = picker::catalog(
                &self.store,
                actor,
                &self.account,
                Some((&self.options.model_id, &self.options.protocol)),
            )
            .await
            .map_err(|_| Stop::Failed("preparation_failed"))?;
            self.options
                .validate(&catalog)
                .map_err(|_| Stop::Failed("preparation_failed"))?;
            Some(catalog)
        };
        let mut protocol = match self.options.protocol.as_str() {
            _ if self.legacy || self.options.protocol == "native" => {
                self.native.ok_or(Stop::Failed("preparation_failed"))?
            }
            "anthropic" => Protocol::Anthropic,
            _ => Protocol::Chat,
        };
        let mut history = Vec::new();
        let mut metadata = None;
        let mut permit = Some(initial);
        let mut samples = Vec::with_capacity(modeltrace::QUERY_COUNT);
        let mut waiting = None;
        let challenges = modeltrace::challenges().into_iter().chain(
            (!self.legacy)
                .then(modeltrace::challenges)
                .into_iter()
                .flatten(),
        );
        for (turn, challenge) in challenges.enumerate() {
            let (receipt, target, body) = loop {
                let at = now();
                if at >= self.expires - Duration::seconds(15) {
                    return Err(Stop::Failed("timeout"));
                }
                let mut tx = self.store.0.begin_with("BEGIN IMMEDIATE").await?;
                let account = Account::load(&mut tx, &self.store, &self.account, at).await?;
                let mut snapshot = account.current();
                if !self.owns(&snapshot) {
                    return Err(Stop::Replaced);
                }
                if let Some(catalog) = initial_catalog.take() {
                    catalog
                        .recheck(&mut tx, &self.account)
                        .await
                        .map_err(|_| Stop::Failed("preparation_failed"))?;
                }
                if !account.can_sample() || !self.same_account(&account) {
                    return Err(Stop::Failed("preparation_failed"));
                }
                let mut reason = account.reason(&self.store, &self.account, at);
                if reason.is_none() && permit.is_none() {
                    permit = slots.clone().try_acquire_owned().ok();
                    if permit.is_none() {
                        reason = Some("workers_busy");
                    }
                }
                if let Some(reason) = reason {
                    if !matches!(reason, "account_busy" | "workers_busy") {
                        return Err(Stop::Skipped(reason));
                    }
                    permit.take();
                    if waiting != Some(reason) {
                        snapshot["status"] = "waiting".into();
                        snapshot["queue_reason"] = reason.into();
                        account
                            .save(&mut tx, &self.store, &self.account, &snapshot, true)
                            .await?;
                        waiting = Some(reason);
                    }
                    tx.commit().await?;
                    tokio::time::sleep(Wait::from_secs(5)).await;
                    continue;
                }
                if !super::super::authorized(&mut tx, &self.owner).await? {
                    return Err(Stop::Failed("preparation_failed"));
                }
                let group = crate::system_tests::reporting_group(&mut tx, &self.account).await?;
                let target = Target::load(
                    &self.store,
                    &mut tx,
                    &account,
                    &self.account,
                    protocol,
                    &self.options.model_id,
                )
                .await
                .ok_or(Stop::Failed("preparation_failed"))?;
                let effort = if self.legacy {
                    "low"
                } else {
                    &self.options.reasoning_effort
                };
                let model = if matches!(protocol, Protocol::Codex | Protocol::Vertex) {
                    target
                        .native_model
                        .as_ref()
                        .map(|model| model.id())
                        .ok_or(Stop::Failed("preparation_failed"))?
                } else {
                    &self.options.model_id
                };
                let (mut body, _) = protocol
                    .payload(model, &challenge.prompt, effort, metadata.as_ref())
                    .ok_or(Stop::Failed("preparation_failed"))?;
                if self.legacy {
                    if metadata.is_none() {
                        metadata = body.get("metadata").cloned();
                    }
                    history.push(protocol.turn("user", &challenge.prompt));
                    body.insert(
                        if protocol == Protocol::Codex {
                            "input"
                        } else {
                            "messages"
                        }
                        .into(),
                        Value::Array(history.clone()),
                    );
                }
                let billed_effort = match protocol {
                    Protocol::ClaudeOAuth | Protocol::Bedrock | Protocol::Vertex
                        if !body.contains_key("output_config") =>
                    {
                        ""
                    }
                    Protocol::Codex if !body.contains_key("reasoning") => "",
                    _ => effort,
                };
                let sample = Sample {
                    account: self.account.clone(),
                    group: group.clone(),
                    stream: body.get("stream").and_then(Value::as_bool).unwrap_or(false),
                    model: self.options.model_id.clone(),
                    effort: billed_effort.into(),
                    request_id: format!("fingerprint:{}:{}", self.id, turn + 1),
                    endpoint: protocol.endpoint(),
                    native_model: target.native_model.clone(),
                    meter_account: target.meter_account,
                };
                if waiting.take().is_some()
                    || snapshot["group_id"].as_str() != group.as_deref()
                    || snapshot["protocol"] != self.options.protocol
                {
                    snapshot["group_id"] = group.into();
                    snapshot["protocol"] = self.options.protocol.clone().into();
                    snapshot["status"] = "running".into();
                    snapshot["queue_reason"] = "".into();
                    account
                        .save(&mut tx, &self.store, &self.account, &snapshot, true)
                        .await?;
                }
                let bytes =
                    serde_json::to_string(&body).map_err(|_| Stop::Failed("internal_error"))?;
                let receipt = sample.admit(tx).await.ok_or(Stop::Failed("save_failed"))?;
                break (receipt, target, bytes);
            };
            let start = std::time::Instant::now();
            let remaining = (self.expires - Duration::seconds(15) - now())
                .to_std()
                .unwrap_or_default()
                .min(Wait::from_secs(90));
            let mut progress = Progress::new(start, challenge.expected, protocol);
            let result = tokio::select! {
                biased;
                _=self.cancelled()=>Err(Failure::Cancelled),
                response=tokio::time::timeout(remaining,target.send(&self.store,&self.account,body,&mut progress))=>response.unwrap_or(Err(Failure::Timeout)),
            };
            let elapsed = start.elapsed();
            let result = progress.finish(result);
            let outcome = match &result {
                Ok(_) => Outcome::Success,
                Err(Failure::Timeout) => Outcome::Timeout,
                Err(Failure::Cancelled) => Outcome::Cancelled,
                Err(_) => Outcome::Failed,
            };
            if !receipt
                .record(
                    &self.store,
                    progress.meter,
                    elapsed,
                    progress.first_ms,
                    outcome,
                )
                .await
            {
                self.update(|s| s["completed"] = json!(turn + 1)).await?;
                return Err(Stop::Failed("save_failed"));
            }
            self.health(progress.health).await?;
            // The receipt has been settled. A depleted account must not retry this probe.
            if let Err(stop) = self.check_quota().await {
                self.update(|s| s["completed"] = json!(turn + 1)).await?;
                return Err(stop);
            }
            let mut error = None;
            let valid = match result {
                Ok(text) => {
                    let sample = challenge.sample(&text);
                    if self.legacy {
                        history.push(protocol.turn("assistant", &text));
                    }
                    sample
                }
                Err(Failure::Cancelled) => return Err(Stop::Replaced),
                Err(Failure::Format) if self.options.protocol == "auto" && samples.is_empty() => {
                    protocol = protocol.other();
                    None
                }
                Err(Failure::Fatal) => {
                    error = Some("upstream_failed");
                    None
                }
                Err(Failure::Timeout) => {
                    error = Some("timeout");
                    None
                }
                Err(_) if self.legacy => {
                    error = Some("upstream_failed");
                    None
                }
                Err(_) => None,
            };
            let accepted = valid.is_some();
            samples.extend(valid);
            self.update(|s| {
                s["completed"] = json!(turn + 1);
                s["valid"] = json!(samples.len());
                if accepted && !self.legacy {
                    s["resolved_protocol"] = protocol.name().into();
                }
            })
            .await?;
            if let Some(reason) = error {
                return Err(Stop::Failed(reason));
            }
            if samples.len() == modeltrace::QUERY_COUNT {
                static SCORING: Semaphore = Semaphore::const_new(1);
                let permit = tokio::select! {
                    permit = SCORING.acquire() => permit.map_err(|_| Stop::Failed("analysis_failed"))?,
                    _ = self.cancelled() => return Err(Stop::Replaced),
                };
                self.check_quota().await?;
                let result = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    modeltrace::analyze(&samples)
                })
                .await;
                let reason = match result {
                    Ok(Ok(scored)) => return Ok(scored),
                    Ok(Err("analysis_timeout")) => "analysis_timeout",
                    _ => "analysis_failed",
                };
                self.check_quota().await?;
                return Err(Stop::Failed(reason));
            }
        }
        self.check_quota().await?;
        Err(Stop::Failed("insufficient_samples"))
    }
}
