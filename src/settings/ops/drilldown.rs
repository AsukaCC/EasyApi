mod filter;
use super::{AdminCredential, Error, IntoResponse, Response, State, Store, authorize, json};
use crate::auth::scoped::ScopedPermission::OpsErrorsRead;
use crate::settings::{cooldown::bad, ok};
use crate::usage_history::ListParams;
use axum::extract::RawQuery;
use filter::Filter;
use serde_json::Value;
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Row {
    kind: String,
    created_us: i64,
    request_id: String,
    platform: String,
    model: Option<String>,
    duration_ms: Option<i64>,
    status_code: Option<i64>,
    error_id: Option<String>,
    phase: Option<String>,
    severity: Option<String>,
    message: Option<String>,
    user_id: Option<String>,
    api_key_id: Option<String>,
    account_id: Option<String>,
    group_id: Option<String>,
    stream: bool,
}
impl Row {
    fn item(self) -> Result<Value, sqlx::Error> {
        let created = chrono::DateTime::from_timestamp_micros(self.created_us)
            .ok_or_else(|| sqlx::Error::Protocol("invalid request timestamp".into()))?;
        let platform = self.platform.trim();
        let mut data = json!({"kind":self.kind,"created_at":created,"request_id":self.request_id.trim(),
            "platform":if platform.is_empty(){"unknown"}else{platform},"stream":self.stream});
        for (k, v) in [
            ("error_id", self.error_id),
            ("user_id", self.user_id),
            ("api_key_id", self.api_key_id),
            ("account_id", self.account_id),
            ("group_id", self.group_id),
        ] {
            if let Some(s) = v {
                data[k] = json!(s);
            }
        }
        for (k, v) in [
            ("model", self.model.as_deref().map(str::trim)),
            ("phase", self.phase.as_deref()),
            ("severity", self.severity.as_deref()),
            ("message", self.message.as_deref()),
        ] {
            if let Some(s) = v.filter(|s| !s.is_empty()) {
                data[k] = json!(s);
            }
        }
        if let Some(n) = self.duration_ms {
            data["duration_ms"] = json!(n);
        }
        if let Some(n) = self.status_code {
            data["status_code"] = json!(n);
        }
        Ok(data)
    }
}

async fn archive_source(db: &mut SqliteConnection, f: &Filter) -> Result<bool, Error> {
    let (native,usage,errors,usage_ready,error_ready,same):(bool,Option<String>,Option<String>,bool,bool,bool)=sqlx::query_as(
        "SELECT i.native_dispatch,u.source_id,e.source_id,
            coalesce(u.records=0,0) OR EXISTS(SELECT 1 FROM ops_usage_drilldown_manifest m WHERE m.source_id=u.source_id AND m.records=u.records),
            coalesce(e.source_rows=0,0) OR EXISTS(SELECT 1 FROM ops_error_detail_manifest d WHERE d.source_id=e.source_id AND d.drilldown_captured=1),
            coalesce(u.source_id=e.source_id,0)
         FROM installation i LEFT JOIN legacy_usage_manifest u USING(singleton)
         LEFT JOIN legacy_error_manifest e USING(singleton) WHERE i.singleton=1")
        .fetch_optional(db).await?.ok_or(Error::Unavailable)?;
    if native {
        if usage.is_some() || errors.is_some() {
            return Err(Error::Unavailable);
        }
        return Ok(false);
    }
    if (f.success && (usage.is_none() || !usage_ready))
        || (f.errors && (errors.is_none() || !error_ready))
        || (f.success && f.errors && !same)
    {
        return Err(Error::Unavailable);
    }
    Ok(true)
}
pub(super) async fn list(
    State(store): State<Store>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(r) = authorize(&store, &credential, &mut tx, OpsErrorsRead, false).await? {
        return Ok(r);
    }
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let f = match Filter::parse(&p, std::time::SystemTime::now().into()) {
        Ok(f) => f,
        Err(msg) => return Ok(bad(msg)),
    };
    let archive = archive_source(&mut tx, &f).await?;
    let total: i64 = f
        .query(archive, true)
        .build_query_scalar()
        .fetch_one(&mut *tx)
        .await?;
    let rows = f
        .query(archive, false)
        .build_query_as::<Row>()
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    let items = rows
        .into_iter()
        .map(Row::item)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ok(
        json!({"items":items,"total":total,"page":f.page,"page_size":f.size,
        "pages":(total/f.size+i64::from(total%f.size!=0)).max(1)}),
    )
    .into_response())
}
