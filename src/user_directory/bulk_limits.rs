use super::{Error, Result, success};
use crate::Store;
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

#[derive(Deserialize)]
struct Scope {
    all: Option<bool>,
    user_ids: Option<Vec<Option<String>>>,
}
#[derive(Deserialize)]
pub(super) struct Limits {
    #[serde(flatten)]
    scope: Scope,
    concurrency: Option<i64>,
    rpm_limit: Option<i64>,
}
#[derive(Deserialize)]
pub(super) struct Concurrency {
    #[serde(flatten)]
    scope: Scope,
    concurrency: Option<i64>,
    mode: Option<String>,
}

enum Targets {
    All,
    Selected(Vec<String>),
}
impl Scope {
    fn targets(self, cap_all: bool) -> Result<Targets> {
        let all = self.all.unwrap_or(false);
        let ids = self.user_ids.unwrap_or_default();
        if !all && ids.is_empty() {
            return Err(Error::Protected("", "user_ids is required unless all=true"));
        }
        if (!all || cap_all) && ids.len() > 500 {
            return Err(Error::Protected("", "user_ids cannot exceed 500"));
        }
        if all {
            return Ok(Targets::All);
        }
        let mut selected = Vec::with_capacity(ids.len());
        for id in ids.into_iter().flatten().filter(|s| !s.is_empty()) {
            let uid = crate::store::storage_uuid(&id).ok_or(Error::BatchWrite)?;
            selected.push(uid);
        }
        selected.sort_unstable();
        selected.dedup();
        Ok(Targets::Selected(selected))
    }
}
impl Targets {
    fn predicate<'a>(&'a self, q: &mut QueryBuilder<'a, Sqlite>) {
        q.push(" WHERE deleted_at IS NULL");
        if let Self::Selected(ids) = self {
            q.push(" AND id IN (");
            let mut list = q.separated(",");
            for id in ids {
                list.push_bind(id);
            }
            q.push(")");
        }
    }
}

enum Change {
    Set {
        concurrency: Option<i64>,
        rpm: Option<i64>,
    },
    Add(i64),
}
trait Request {
    fn validate(self) -> Result<(Targets, Change)>;
}
impl Request for Limits {
    fn validate(self) -> Result<(Targets, Change)> {
        if self.concurrency.is_some_and(|c| c < 0) {
            return Err(Error::Protected(
                "",
                "Invalid request: Key: 'BatchUpdateLimitsRequest.Concurrency' Error:Field validation for 'Concurrency' failed on the 'min' tag",
            ));
        }
        if self.rpm_limit.is_some_and(|r| r < 0) {
            return Err(Error::Protected(
                "",
                "Invalid request: Key: 'BatchUpdateLimitsRequest.RPMLimit' Error:Field validation for 'RPMLimit' failed on the 'min' tag",
            ));
        }
        if self.concurrency.is_none() && self.rpm_limit.is_none() {
            return Err(Error::Protected(
                "",
                "at least one of concurrency or rpm_limit is required",
            ));
        }
        Ok((
            self.scope.targets(false)?,
            Change::Set {
                concurrency: self.concurrency,
                rpm: self.rpm_limit,
            },
        ))
    }
}
impl Request for Concurrency {
    fn validate(self) -> Result<(Targets, Change)> {
        let n = self.concurrency.unwrap_or_default();
        let change = match self.mode.as_deref() {
            Some("add") => Change::Add(n),
            Some("set") => Change::Set {
                concurrency: Some(n.max(0)),
                rpm: None,
            },
            None | Some("") => {
                return Err(Error::Protected(
                    "",
                    "Invalid request: Key: 'BatchUpdateConcurrencyRequest.Mode' Error:Field validation for 'Mode' failed on the 'required' tag",
                ));
            }
            _ => {
                return Err(Error::Protected(
                    "",
                    "Invalid request: Key: 'BatchUpdateConcurrencyRequest.Mode' Error:Field validation for 'Mode' failed on the 'oneof' tag",
                ));
            }
        };
        Ok((self.scope.targets(true)?, change))
    }
}

type Body<T> = std::result::Result<Json<T>, JsonRejection>;
pub(super) async fn limits(
    State(store): State<Store>,
    h: HeaderMap,
    body: Body<Limits>,
) -> Result<Response> {
    run(store, h, body).await
}
pub(super) async fn concurrency(
    State(store): State<Store>,
    h: HeaderMap,
    body: Body<Concurrency>,
) -> Result<Response> {
    run(store, h, body).await
}
async fn run<T: Request>(store: Store, h: HeaderMap, body: Body<T>) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &claims).await?;
    let (scope, change) = body
        .map_err(|_| Error::Protected("", "Invalid request: invalid JSON body"))?
        .0
        .validate()?;
    let affected = apply(&mut tx, &scope, change).await?;
    tx.commit().await?;
    Ok(success(json!({"affected":affected})))
}

async fn apply(db: &mut SqliteConnection, scope: &Targets, change: Change) -> Result<u64> {
    if matches!(scope,Targets::Selected(ids) if ids.is_empty()) {
        return Ok(0);
    }
    let int4 = |n| i32::try_from(n).map_err(|_| Error::BatchWrite);
    let mut q =
        QueryBuilder::new("UPDATE users SET updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')");
    match change {
        Change::Set { concurrency, rpm } => {
            if let Some(n) = concurrency {
                q.push(",concurrency=").push_bind(int4(n)?);
            }
            if let Some(n) = rpm {
                q.push(",rpm_limit=").push_bind(int4(n)?);
            }
        }
        Change::Add(delta) => {
            let delta = int4(delta)?;
            // SQLite integers are wider than the original PG int4 columns.
            // Under the same writer lock, reject the whole batch on overflow.
            if delta > 0 {
                let mut check = QueryBuilder::new("SELECT EXISTS(SELECT 1 FROM users");
                scope.predicate(&mut check);
                check
                    .push(" AND concurrency>")
                    .push_bind(i32::MAX - delta)
                    .push(")");
                if check
                    .build_query_scalar::<bool>()
                    .fetch_one(&mut *db)
                    .await?
                {
                    return Err(Error::BatchWrite);
                }
            }
            q.push(",concurrency=max(0,concurrency+")
                .push_bind(delta)
                .push(")");
        }
    }
    scope.predicate(&mut q);
    Ok(q.build()
        .execute(db)
        .await
        .map_err(|_| Error::BatchWrite)?
        .rows_affected())
}
