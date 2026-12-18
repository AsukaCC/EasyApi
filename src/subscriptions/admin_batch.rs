use super::*;
use axum::extract::rejection::JsonRejection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Connection;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

const DAY: i64 = 86_400_000_000;
fn now_us() -> i64 {
    DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros()
}
const UNAVAILABLE: Error = Error::Rejected(
    StatusCode::SERVICE_UNAVAILABLE,
    "IDEMPOTENCY_STORE_UNAVAILABLE",
    "idempotency store unavailable",
);
const BAD: Error = Error::Rejected(
    StatusCode::BAD_REQUEST,
    "INVALID_REQUEST",
    "subscription_ids must contain non-empty subscription IDs",
);

#[derive(Deserialize, Serialize)]
pub(super) struct Weekly {
    subscription_ids: Vec<String>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Issue {
    subscription_ids: Vec<String>,
    quantity: i64,
    #[serde(default, deserialize_with = "days_or_zero")]
    validity_days: i64,
}
fn days_or_zero<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<i64, D::Error> {
    Ok(Option::<i64>::deserialize(d)?.unwrap_or(0))
}

pub(super) trait Batch: Serialize + Send + Sync + 'static {
    const PREFIX: &'static str;
    const PATH: &'static str;
    const ROWS: &'static str = "items";
    fn action(&self) -> Option<&bulk_action::Input> {
        None
    }
    fn ids(&self) -> &[String];
    fn check(&self) -> Result<()> {
        Ok(())
    }
    fn grant(&self) -> Option<(i64, i64)> {
        None
    }
}
impl Batch for Weekly {
    const PREFIX: &'static str = "admin_weekly";
    const PATH: &'static str = "reset-weekly";
    fn ids(&self) -> &[String] {
        &self.subscription_ids
    }
}
impl Batch for Issue {
    const PREFIX: &'static str = "admin_issue";
    const PATH: &'static str = "reset-cards/issue";
    fn ids(&self) -> &[String] {
        &self.subscription_ids
    }
    fn check(&self) -> Result<()> {
        if !(1..=1000).contains(&self.quantity) || !(0..=3650).contains(&self.validity_days) {
            return Err(Error::Rejected(
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
                "invalid reset card quantity or validity days",
            ));
        }
        Ok(())
    }
    fn grant(&self) -> Option<(i64, i64)> {
        Some((
            self.quantity,
            if self.validity_days == 0 {
                30
            } else {
                self.validity_days
            },
        ))
    }
}

fn fingerprint<B: Batch>(actor: &str, body: &B) -> Result<String> {
    let payload = serde_json::to_string(body)
        .map_err(|_| Error::Storage)?
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Ok(hex::encode(Sha256::digest(format!(
        "POST\n/api/v1/admin/subscriptions/{}\nadmin:{actor}\n{payload}",
        B::PATH
    ))))
}

async fn authorize<B: Batch>(
    db: &mut SqliteConnection,
    claims: &auth::AdminProof,
) -> Result<String> {
    let actor = Store::admin_on(db, claims).await?;
    if !crate::admin_compliance::accepted_on(db, &actor.id).await? {
        return Err(Error::Rejected(
            StatusCode::LOCKED,
            "ADMIN_COMPLIANCE_ACK_REQUIRED",
            "administrator compliance acknowledgement is required",
        ));
    }
    repo::policy(db, true, true).await?;
    let proven:bool=sqlx::query_scalar(&format!("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest) AND NOT EXISTS(SELECT 1 FROM legacy_payment_config)) OR EXISTS(SELECT 1 FROM certified_payment_config JOIN legacy_{}_manifest USING(singleton,source_id))",B::PREFIX)).fetch_one(db).await?;
    if !proven {
        return Err(Error::Unproven);
    }
    Ok(actor.id)
}

const KEY_CONFLICT: Error = Error::Rejected(
    StatusCode::CONFLICT,
    "IDEMPOTENCY_KEY_CONFLICT",
    "idempotency key reused with different payload",
);

enum Start {
    Local(Option<i64>),
    Replay(Value),
}

// The service is single-process. This registry only signals a live request;
// SQLite, not this guard, prevents duplicate mutations after a process restart.
#[derive(Default, Clone)]
pub(super) struct RunningActions(Arc<Mutex<HashMap<String, String>>>);
struct Flight {
    running: RunningActions,
    key: String,
}
impl RunningActions {
    fn claim(&self, key: &str, fp: &str) -> Result<Flight> {
        let mut running = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prior) = running.get(key) {
            return Err(if prior == fp {
                Error::InProgress
            } else {
                KEY_CONFLICT
            });
        }
        running.insert(key.to_owned(), fp.to_owned());
        Ok(Flight {
            running: self.clone(),
            key: key.to_owned(),
        })
    }
}
impl Drop for Flight {
    fn drop(&mut self) {
        self.running
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key);
    }
}

/// Completed or imported confirmations must take the normal database replay path.
async fn needs_live_reservation(
    db: &mut SqliteConnection,
    key: &str,
    fp: &str,
    count: usize,
) -> Result<bool> {
    let prior = sqlx::query_as::<_,(String,bool,i64)>(
        "SELECT fingerprint,imported,(SELECT count(*) FROM admin_bulk_action_items i WHERE i.request_id=r.id)
         FROM admin_bulk_action_requests r WHERE key_hash=? AND expires_us>?"
    ).bind(key).bind(now_us()).fetch_optional(db).await?;
    match prior {
        Some((old, _, _)) if old != fp => Err(KEY_CONFLICT),
        Some((_, imported, n)) => Ok(!imported && n < count as i64),
        None => Ok(true),
    }
}

fn summary<B: Batch>(results: Vec<Value>, with_grants: bool) -> Value {
    let count = results.iter().filter(|r| r["success"] == true).count();
    let sum = with_grants.then(|| {
        results
            .iter()
            .filter_map(|v| v["issued_count"].as_i64())
            .sum::<i64>()
    });
    let mut v = json!({"success_count":count,"failed_count":results.len()-count,(B::ROWS):results});
    if let Some(total) = sum {
        v["total_issued"] = json!(total);
    }
    v
}
async fn start<B: Batch>(
    db: &mut SqliteConnection,
    key: Option<&str>,
    fp: &str,
    ids: &[&str],
) -> Result<Start> {
    let Some(key) = key else {
        return Ok(Start::Local(None));
    };
    let now = now_us();
    let prefix = B::PREFIX;
    sqlx::query(&format!("DELETE FROM {prefix}_requests WHERE id IN (SELECT id FROM {prefix}_requests WHERE expires_us<=?1 LIMIT 128) OR (key_hash=?2 AND expires_us<=?1)")).bind(now).bind(key).execute(&mut *db).await?;
    let (id,prior,imported,receipt)=sqlx::query_as::<_,(i64,String,bool,Option<String>)>(&format!("INSERT INTO {prefix}_requests(key_hash,fingerprint,expires_us) VALUES(?,?,?) ON CONFLICT(key_hash) DO UPDATE SET key_hash=excluded.key_hash RETURNING id,fingerprint,imported,receipt")).bind(key).bind(fp).bind(now+DAY).fetch_one(&mut *db).await?;
    if prior != fp {
        return Err(KEY_CONFLICT);
    }
    if !imported {
        if B::ROWS == "results" {
            let rows: Vec<String> = sqlx::query_scalar(
                "SELECT result FROM admin_bulk_action_items WHERE request_id=? ORDER BY ordinal",
            )
            .bind(id)
            .fetch_all(&mut *db)
            .await?;
            if rows.len() == ids.len() {
                let results = rows
                    .iter()
                    .map(|r| serde_json::from_str(r))
                    .collect::<std::result::Result<_, _>>()
                    .map_err(|_| UNAVAILABLE)?;
                return Ok(Start::Replay(summary::<B>(results, false)));
            }
        }
        return Ok(Start::Local(Some(id)));
    }
    let data: Value =
        serde_json::from_str(receipt.as_deref().ok_or(UNAVAILABLE)?).map_err(|_| UNAVAILABLE)?;
    let items = data[B::ROWS].as_array().ok_or(UNAVAILABLE)?;
    if !items
        .iter()
        .map(|v| v["subscription_id"].as_str())
        .eq(ids.iter().map(|id| Some(*id)))
    {
        return Err(UNAVAILABLE);
    }
    Ok(Start::Replay(data))
}

async fn apply(db: &mut SqliteConnection, id: &str) -> Result<Value> {
    let now = now_us();
    let (owner,group,active)=sqlx::query_as::<_,(String,String,bool)>("SELECT user_id,group_id,status='active' AND deleted_at IS NULL AND expires_at_us>? FROM user_subscriptions WHERE id=?").bind(now).bind(id).fetch_optional(&mut *db).await?.ok_or(admin::NOT_FOUND)?;
    if !active {
        return Err(Error::Rejected(
            StatusCode::FORBIDDEN,
            "SUBSCRIPTION_INACTIVE",
            "subscription is not active",
        ));
    }
    consume::require_weekly_group(db, &group).await?;
    consume::reset_week(db, id, &owner, now).await?;
    Ok(
        json!({"subscription_id":id,"success":true,"reset_at":stamp(now)?,"weekly_window_end":stamp(now+7*DAY)?}),
    )
}

struct Grant {
    quantity: i64,
    days: i64,
    source: String,
}

enum Work<'a> {
    Weekly,
    Issue(&'a Grant),
    Action(&'a bulk_action::Input, Tz, tokio::time::Instant),
}
async fn issue(db: &mut SqliteConnection, id: &str, admin: &str, grant: &Grant) -> Result<Value> {
    let (owner,group,revoked)=sqlx::query_as::<_,(String,String,bool)>("SELECT user_id,group_id,deleted_at IS NOT NULL OR status='revoked' FROM user_subscriptions WHERE id=?").bind(id).fetch_optional(&mut *db).await?.ok_or(admin::NOT_FOUND)?;
    if revoked {
        return Err(Error::Rejected(
            StatusCode::FORBIDDEN,
            "RESET_CARD_FORBIDDEN",
            "reset card cannot be used for this subscription",
        ));
    }
    let issued = activate::CardGrant {
        sub: id,
        uid: &owner,
        gid: &group,
        kind: "admin_issue",
        source: &grant.source,
        issuer: Some(admin),
        n: grant.quantity,
        days: grant.days,
    }
    .insert(db, now_us())
    .await?;
    Ok(json!({"subscription_id":id,"issued_count":issued,"success":true}))
}

async fn item<B: Batch>(
    store: &Store,
    claims: &auth::AdminProof,
    request: Option<i64>,
    ordinal: i64,
    id: &str,
    work: &Work<'_>,
) -> Result<(Value, bool)> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = authorize::<B>(&mut tx, claims).await?;
    if let Some(request) = request
        && let Some(prior) = sqlx::query_scalar::<_, String>(&format!(
            "SELECT result FROM {}_items WHERE request_id=? AND ordinal=?",
            B::PREFIX
        ))
        .bind(request)
        .bind(ordinal)
        .fetch_optional(&mut *tx)
        .await?
    {
        let v = serde_json::from_str(&prior).map_err(|_| Error::Storage)?;
        tx.commit().await?;
        return Ok((v, true));
    }
    let mut sp = tx.begin().await?;
    let result = match work {
        Work::Issue(g) => issue(&mut sp, id, &actor, g).await,
        Work::Weekly => apply(&mut sp, id).await,
        Work::Action(input, zone, deadline) => {
            let mutation = input.apply(&mut sp, &actor, id, *zone);
            let expired = || {
                Error::Rejected(
                    StatusCode::REQUEST_TIMEOUT,
                    "DEADLINE_EXCEEDED",
                    "context deadline exceeded",
                )
            };
            if tokio::time::Instant::now() >= *deadline {
                Err(expired())
            } else {
                tokio::time::timeout_at(*deadline, mutation)
                    .await
                    .unwrap_or_else(|_| Err(expired()))
            }
        }
    };
    let v = match result {
        Ok(v) => {
            sp.commit().await?;
            v
        }
        Err(e) => {
            sp.rollback().await?;
            if matches!(work, Work::Action(..)) {
                let msg = match e {
                    Error::Rejected(_, _, msg) => msg,
                    _ => "internal error",
                };
                json!({"subscription_id":id,"success":false,"error":msg})
            } else {
                let (status, reason, msg) = match e {
                    Error::Rejected(s, r, m) => (s, r, m),
                    _ => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "RESET_CARD_SERVICE_UNAVAILABLE",
                        "reset card service is unavailable",
                    ),
                };
                let mut v = json!({"subscription_id":id,"success":false,"error_code":reason,"error":format!("error: code={} reason=\"{reason}\" message=\"{msg}\" metadata=map[]",status.as_u16())});
                if matches!(work, Work::Issue(_)) {
                    v["issued_count"] = json!(0);
                }
                v
            }
        }
    };
    if let Some(request) = request {
        sqlx::query(&format!(
            "INSERT INTO {}_items(request_id,ordinal,result) VALUES(?,?,?)",
            B::PREFIX
        ))
        .bind(request)
        .bind(ordinal)
        .bind(v.to_string())
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok((v, false))
}

pub(super) async fn handler<B: Batch>(
    State((store, zone)): State<(Store, Tz)>,
    running: Option<axum::Extension<RunningActions>>,
    h: HeaderMap,
    body: std::result::Result<Json<B>, JsonRejection>,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    // Authorize and validate before reserving the local key. Readers in WAL
    // mode need not queue behind the batch's per-item writer.
    let mut read = store.0.begin().await?;
    let actor = authorize::<B>(&mut read, &claims).await?;
    let Json(body) = body.map_err(|_| {
        if B::ROWS == "results" {
            Error::BadRequest("Invalid request: invalid bulk subscription action")
        } else {
            BAD
        }
    })?;
    body.check()?;
    if body.ids().is_empty() || body.ids().iter().any(|x| x.trim().is_empty()) {
        return Err(BAD);
    }
    let mut seen = HashSet::new();
    let ids: Vec<_> = body
        .ids()
        .iter()
        .map(|x| x.trim())
        .filter(|id| seen.insert(*id))
        .collect();
    let key = consume::key(&h)?;
    let grant = body.grant().map(|(quantity, days)| Grant {
        quantity,
        days,
        source: if key.is_some() {
            h["idempotency-key"]
                .to_str()
                .expect("validated key")
                .trim()
                .into()
        } else {
            uuid::Uuid::now_v7().to_string()
        },
    });
    let fp = fingerprint(&actor, &body)?;
    let mut flight = None;
    if let (Some(_), Some(key)) = (body.action(), key.as_deref()) {
        let claim = needs_live_reservation(&mut read, key, &fp, ids.len()).await?;
        if claim {
            flight = Some(running.as_ref().ok_or(Error::Internal)?.claim(key, &fp)?);
        }
    }
    read.commit().await?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    authorize::<B>(&mut tx, &claims).await?;
    let start = start::<B>(&mut tx, key.as_deref(), &fp, &ids).await?;
    // A receipt can expire between the read and the write transaction.
    if flight.is_none()
        && let (Start::Local(Some(_)), Some(_), Some(key)) = (&start, body.action(), key.as_deref())
    {
        flight = Some(running.as_ref().ok_or(Error::Internal)?.claim(key, &fp)?);
    }
    tx.commit().await?;
    let (data, replay) = match start {
        Start::Replay(v) => {
            if let Some(g) = &grant
                && v["items"].as_array().ok_or(UNAVAILABLE)?.iter().any(|row| {
                    row["issued_count"]
                        .as_i64()
                        .is_none_or(|n| !(0..=g.quantity).contains(&n))
                })
            {
                return Err(UNAVAILABLE);
            }
            (v, true)
        }
        Start::Local(req) => {
            // A confirmed bulk action runs independently of the HTTP connection. The
            // per-item result and mutation commit together even if the response is lost.
            let detached = body.action().is_some();
            let ids: Vec<String> = ids.into_iter().map(str::to_owned).collect();
            let execute = async move {
                let _flight = flight;
                let work = match (body.action(), grant.as_ref()) {
                    (Some(input), _) => Work::Action(
                        input,
                        zone,
                        tokio::time::Instant::now() + std::time::Duration::from_secs(120),
                    ),
                    (_, Some(g)) => Work::Issue(g),
                    _ => Work::Weekly,
                };
                let mut results = Vec::with_capacity(ids.len());
                let mut replay = true;
                for (n, id) in ids.into_iter().enumerate() {
                    let (v, reused) = item::<B>(&store, &claims, req, n as i64, &id, &work).await?;
                    replay &= reused;
                    results.push(v);
                }
                Ok::<_, Error>((summary::<B>(results, grant.is_some()), replay))
            };
            if detached {
                tokio::spawn(execute).await.map_err(|_| Error::Internal)??
            } else {
                execute.await?
            }
        }
    };
    let mut r = ok(data).into_response();
    if replay {
        r.headers_mut()
            .insert("x-idempotency-replayed", "true".parse().unwrap());
    }
    Ok(r)
}
