//! Historical account reconciliation and repair helpers.
mod repair;
mod worker;

use super::*;
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use axum::response::{ErrorResponse, Result as HttpResult};
use futures_util::TryStreamExt;
use serde::Serialize;
use sqlx::SqliteConnection;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Reason {
    MissingRefreshToken,
    MissingAccessToken,
    MissingExpiry,
    InvalidExpiry,
    NearExpiry,
    CredentialRejected,
}

impl Reason {
    fn classify(fields: &dto::Object, window: i64) -> Option<Self> {
        if text(fields, "refresh_token").is_empty() {
            return Some(Self::MissingRefreshToken);
        }
        if text(fields, "access_token").is_empty() {
            return Some(Self::MissingAccessToken);
        }
        let raw = fields.get("expires_at");
        if !raw.is_some_and(|v| v.is_number() || v.as_str().is_some_and(|s| !s.trim().is_empty())) {
            return Some(Self::MissingExpiry);
        }
        let Some(end) = expiry(fields) else {
            return Some(Self::InvalidExpiry);
        };
        let now = DateTime::<Utc>::from(SystemTime::now());
        (end <= now + chrono::Duration::seconds(window)).then_some(Self::NearExpiry)
    }
}

const CANDIDATES: &str = " FROM upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id
 WHERE a.deleted_at IS NULL AND a.platform='grok' AND a.account_type='oauth' AND d.status='active' AND d.schedulable=1";

struct Candidate {
    id: String,
    reason: Reason,
    tag: Vec<u8>,
    proxy: Option<String>,
}
struct Page {
    scanned: usize,
    next: Option<String>,
    candidates: Vec<Candidate>,
}

async fn page(
    store: &Store,
    db: &mut SqliteConnection,
    cursor: &str,
    limit: i64,
    select: impl Fn(&str, &dto::PrivateFields, Option<i64>) -> Option<Reason>,
) -> Result<Page> {
    let mut page = Page {
        scanned: 0,
        next: None,
        candidates: Vec::new(),
    };
    let sql = format!(
        "SELECT a.id,a.proxy_id,d.envelope,d.temp_unschedulable_until {CANDIDATES} AND a.id>? ORDER BY a.id LIMIT ?"
    );
    let mut rows = sqlx::query_as::<_, (String, Option<String>, Vec<u8>, Option<i64>)>(&sql)
        .bind(cursor)
        .bind(limit)
        .fetch(db);
    while let Some((id, proxy, envelope, until)) = rows.try_next().await? {
        page.scanned += 1;
        if page.scanned == limit as usize {
            page.next = Some(id.clone());
        }
        let fields = crypto::open(&store.1, &id, &envelope)?;
        if let Some(reason) = select(&id, &fields, until) {
            let tag = crypto::credential_tag(&store.1, "grok", "oauth", &fields.credentials)?;
            page.candidates.push(Candidate {
                id,
                reason,
                tag,
                proxy,
            });
        }
    }
    Ok(page)
}

async fn authorize(db: &mut SqliteConnection, actor: &AdminCredential) -> HttpResult<()> {
    crate::accounts::openai_oauth::authorized(db, actor, ScopedPermission::FullAccess).await?;
    Ok(())
}
