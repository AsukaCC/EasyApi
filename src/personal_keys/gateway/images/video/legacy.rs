//! Look up imported Redis entries with the exact upstream key derivation.
//! The restored account must have a verified source-to-local ID mapping.
use super::{billing::Job, *};
use crate::Store;
use serde::{Deserialize, Serialize};

const BINDING: &str = "sticky_session:";
const PENDING: &str = "grok_video_pending:";
const CLAIM: &str = "grok_video_billed:";
fn index(store: &Store, raw: &str) -> Vec<u8> {
    crypto::digest(&store.1, b"legacy/grok-video-cache/v1", raw.as_bytes())
}
pub(super) fn stable_id(task: &str) -> String {
    if task.starts_with("grok-video:") {
        task.into()
    } else {
        format!("grok-video:{task}")
    }
}
pub(super) fn charge_tag(store: &Store, stable: &str) -> Vec<u8> {
    store.billing_request_tag(stable)
}
fn binding_key(group: &str, owner_seed: &str) -> String {
    let hash = xxhash_rust::xxh64::xxh64(owner_seed.as_bytes(), 0);
    format!("{BINDING}{group}:openai:grok-video:{hash:016x}")
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Pending {
    model: String,
    billing_model: String,
    upstream_model: String,
    original_model: String,
    video_resolution: String,
    video_duration_seconds: i64,
    created_at: String,
}
impl Pending {
    fn billing(&self) -> &str {
        [&self.billing_model, &self.model, &self.original_model]
            .into_iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .unwrap_or("grok-imagine-video")
    }
}

pub(super) async fn find(g: &Gateway, auth: &mut usage::Authorized, task: &str) -> Result<Job> {
    let group = auth
        .row
        .group_id
        .as_deref()
        .ok_or_else(super::lookup::missing)?;
    read(
        &mut auth.tx,
        &g.store,
        &auth.row.user_id,
        &auth.row.id,
        group,
        task,
        auth.now,
    )
    .await
}
async fn read(
    db: &mut sqlx::SqliteConnection,
    store: &Store,
    user: &str,
    key: &str,
    group: &str,
    task: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Job> {
    let seed = format!("{user}:{key}:{task}");
    let binding = index(store, &binding_key(group, &seed));
    let pending = index(store, &format!("{PENDING}{seed}"));
    let found:Option<(String,Option<String>)>=sqlx::query_as(
        "SELECT o.account_id,p.value FROM legacy_grok_video_cache b
         JOIN account_import_origins o ON o.source_id=b.source_id AND o.source_account_id=b.value
         LEFT JOIN legacy_grok_video_cache p ON p.tag=? AND p.kind='pending' AND p.source_id=b.source_id AND p.expires_ms>?
         WHERE b.tag=? AND b.kind='binding' AND b.expires_ms>?")
        .bind(pending).bind(now.timestamp_millis()).bind(binding).bind(now.timestamp_millis()).fetch_optional(db).await?;
    let (account_id, raw) = found.ok_or_else(super::lookup::missing)?;
    let has_quote = raw.is_some();
    let p: Pending = raw
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default();
    let model = p.billing().to_owned();
    Ok(Job {
        account_id,
        upstream_model: if p.upstream_model.is_empty() {
            model.clone()
        } else {
            p.upstream_model
        },
        model: if p.original_model.is_empty() {
            model.clone()
        } else {
            p.original_model
        },
        billing_model: model,
        seconds: has_quote.then(|| crate::image_request::video::duration(p.video_duration_seconds)),
        resolution: groups::video_resolution(&p.video_resolution)
            .unwrap_or("480p")
            .into(),
        created_us: chrono::DateTime::parse_from_rfc3339(&p.created_at)
            .map_or(now.timestamp_micros(), |t| t.timestamp_micros()),
        user_id: user.to_owned(),
        key_id: key.to_owned(),
        group_id: group.into(),
        payload_tag: crypto::digest(&store.1, b"legacy/grok-video/payload/v1", seed.as_bytes()),
    })
}

pub(super) async fn claimed(
    db: &mut sqlx::SqliteConnection,
    store: &Store,
    job: &Job,
    task: &str,
    tag: &[u8],
) -> Result<bool> {
    let raw = format!("{CLAIM}{}:{}:{task}", job.user_id, job.key_id);
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_grok_video_debits WHERE key_id=? AND charge_tag=?)
        OR EXISTS(SELECT 1 FROM legacy_grok_video_cache WHERE tag=? AND kind='claim' AND expires_ms>CAST(unixepoch('subsec')*1000 AS INTEGER))")
        .bind(&job.key_id).bind(tag).bind(index(store,&raw)).fetch_one(db).await?)
}

#[cfg(feature = "legacy-postgres")]
mod import;

#[cfg(all(test, feature = "legacy-postgres"))]
mod tests;
