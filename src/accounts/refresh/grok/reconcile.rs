//! Administrator-initiated reconciliation of already registered Grok OAuth accounts.
mod repair;
mod worker;

use super::*;
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use axum::response::{ErrorResponse, Result as HttpResult};
use futures_util::TryStreamExt;
use serde::Serialize;
use sqlx::SqliteConnection;
#[derive(Default, Deserialize)]
struct Request {
    dry_run: Option<bool>,
    apply: Option<bool>,
    after_id: Option<String>,
    limit: Option<i64>,
    refresh_window_seconds: Option<i64>,
}
struct Options {
    apply: bool,
    cursor: String,
    limit: i64,
    window: i64,
}
impl Options {
    fn parse(body: &[u8]) -> Result<Self> {
        let req: Request = serde_json::from_slice::<Option<Request>>(body)
            .map_err(|_| Error::Bad("Invalid request"))?
            .unwrap_or_default();
        let bad = |reason, message| Error::ProxyFailure(StatusCode::BAD_REQUEST, reason, message);
        let apply = req.apply.unwrap_or(false);
        if apply == req.dry_run.unwrap_or(true) {
            return Err(bad(
                "GROK_OAUTH_RECONCILE_MODE_INVALID",
                "apply requires dry_run=false and apply=true",
            ));
        }
        let window = req.refresh_window_seconds.unwrap_or_default();
        if !(0..=86400).contains(&window) {
            return Err(bad(
                "GROK_OAUTH_RECONCILE_WINDOW_INVALID",
                "refresh_window_seconds is outside the allowed range",
            ));
        }
        let raw = req.after_id.as_deref().unwrap_or("").trim();
        let cursor = if raw.is_empty() {
            uuid::Uuid::nil()
        } else {
            uuid::Uuid::parse_str(raw).map_err(|_| {
                bad(
                    "GROK_OAUTH_RECONCILE_CURSOR_INVALID",
                    "after_id must be empty or a valid UUID",
                )
            })?
        };
        let limit = match req.limit.unwrap_or_default() {
            0 => 50,
            n @ 1..=500 => n,
            _ => {
                return Err(bad(
                    "GROK_OAUTH_RECONCILE_LIMIT_INVALID",
                    "limit is outside the allowed reconciliation page range",
                ));
            }
        };
        Ok(Self {
            apply,
            cursor: cursor.to_string(),
            limit,
            window: window.max(3600),
        })
    }
}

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
    fn action(self) -> &'static str {
        match self {
            Self::MissingRefreshToken | Self::CredentialRejected => "block_account",
            _ => "refresh_credentials",
        }
    }
}

#[derive(Serialize)]
struct Item {
    account_id: String,
    reason: Reason,
    action: &'static str,
    outcome: &'static str,
}
#[derive(Default, Serialize)]
struct Report {
    dry_run: bool,
    scanned: usize,
    actionable: usize,
    would_block: usize,
    would_refresh: usize,
    blocked: usize,
    refreshed: usize,
    skipped: usize,
    failed: usize,
    partial: usize,
    items: Vec<Item>,
    next_after_id: String,
    has_more: bool,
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

async fn plan(
    store: &Store,
    db: &mut SqliteConnection,
    options: &Options,
) -> Result<(Report, Vec<Candidate>)> {
    let page = page(store, db, &options.cursor, options.limit, |_, fields, _| {
        Reason::classify(&fields.credentials, options.window)
    })
    .await?;
    let actionable = page.candidates.len();
    let would_block = page
        .candidates
        .iter()
        .filter(|c| c.reason == Reason::MissingRefreshToken)
        .count();
    Ok((
        Report {
            dry_run: !options.apply,
            scanned: page.scanned,
            actionable,
            would_block,
            would_refresh: actionable - would_block,
            skipped: page.scanned - actionable,
            has_more: page.next.is_some(),
            next_after_id: page.next.unwrap_or_default(),
            ..Report::default()
        },
        page.candidates,
    ))
}

async fn authorize(db: &mut SqliteConnection, actor: &AdminCredential) -> HttpResult<()> {
    crate::accounts::openai_oauth::authorized(db, actor, ScopedPermission::FullAccess).await?;
    Ok(())
}

pub(in crate::accounts) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    body: Bytes,
) -> HttpResult<Response> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    authorize(&mut tx, &actor).await?;
    let options = Options::parse(&body)?;
    let (mut report, planned) = plan(&store, &mut tx, &options).await?;
    tx.commit().await.map_err(Error::from)?;
    let mut failures = 0;
    let threshold = store.8.grok_refresh.threshold;
    for candidate in planned {
        let account_id = candidate.id.clone();
        let mut reason = candidate.reason;
        let outcome = if !options.apply {
            "planned"
        } else if failures >= threshold && reason != Reason::MissingRefreshToken {
            report.skipped += 1;
            "skipped"
        } else {
            use repair::Outcome::*;
            // Finish the currently dispatched rotation even if the operator disconnects.
            let store = store.clone();
            let actor = actor.clone();
            let (connection, request) = tokio::sync::watch::channel(());
            let result = tokio::spawn(async move {
                repair::apply(
                    &store,
                    repair::Origin::Admin(&actor),
                    &candidate,
                    options.window,
                    connection,
                )
                .await
            })
            .await
            .map_err(|_| Error::Storage)?;
            drop(request);
            match result {
                Err(repair::Failure::Access(error)) => return Err(error),
                Err(repair::Failure::Store) | Ok(ProviderFailure) => {
                    failures = threshold;
                    report.failed += 1;
                    "failed"
                }
                Ok(Failed) => {
                    failures += 1;
                    report.failed += 1;
                    "failed"
                }
                Ok(Skipped) => {
                    report.skipped += 1;
                    "skipped"
                }
                Ok(Blocked) => {
                    report.blocked += 1;
                    "applied"
                }
                Ok(Rejected) => {
                    reason = Reason::CredentialRejected;
                    report.blocked += 1;
                    failures = 0;
                    "applied"
                }
                Ok(Refreshed) => {
                    report.refreshed += 1;
                    failures = 0;
                    "applied"
                }
            }
        };
        report.items.push(Item {
            account_id,
            reason,
            action: reason.action(),
            outcome,
        });
    }
    authorize(&mut *store.0.acquire().await.map_err(Error::from)?, &actor).await?;
    Ok(private_reply(
        serde_json::to_value(report).map_err(|_| Error::Storage)?,
    ))
}
