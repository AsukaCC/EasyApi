use super::*;
use crate::accounts::{
    grok_quota::{Report, SNAPSHOT},
    probe_account,
};
use crate::auth::scoped::ScopedPermission;

const MODEL: &str = "grok-4.5";
const REQUEST: Error = Error::ProxyFailure(
    StatusCode::BAD_GATEWAY,
    "GROK_QUOTA_PROBE_REQUEST_FAILED",
    "upstream quota probe failed",
);

pub(super) async fn authorize(db: &mut SqliteConnection, actor: &AdminCredential) -> Result<()> {
    crate::accounts::openai_oauth::authorized(db, actor, ScopedPermission::FullAccess)
        .await
        .map(|_| ())
        .map_err(|_| Error::Denied)
}

type Limit = (Option<i64>, Option<i64>);
async fn limit(db: &mut SqliteConnection, id: &str) -> Result<Limit> {
    Ok(sqlx::query_as(
        "SELECT rate_limited_at,rate_limit_reset_at FROM upstream_account_data WHERE account_id=?",
    )
    .bind(id)
    .fetch_one(db)
    .await?)
}

pub(super) async fn fetch(
    store: &Store,
    actor: &AdminCredential,
    id: &str,
    before: &Source,
) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    authorize(&mut tx, actor).await?;
    let current = Source::load(store, &mut tx, actor, id).await?;
    if before.version() != current.version() {
        return Err(CHANGED);
    }
    let previous = limit(&mut tx, id).await?;
    let default = crate::settings::grok::default_endpoint(&mut tx).await?;
    tx.commit().await?;
    let url = before.responses_url(store, default)?;
    let (client, headers) =
        http::client(store, before, &url, "application/json, text/event-stream").await?;
    let request = client
        .post(url.clone())
        .timeout(Duration::from_secs(20))
        .body(json!({"model":MODEL,"input":"hi","stream":true}).to_string());
    let response = request.send().await.map_err(|_| REQUEST)?;
    let status = response.status();
    let now = DateTime::<Utc>::from(SystemTime::now());
    let mut report = Report::read(
        response.headers(),
        status.as_u16(),
        now.timestamp(),
        MODEL,
        &|v| {
            probe_account::echoes_secret(
                &before.fields.credentials,
                Some(&url),
                before.proxy.as_ref(),
                &headers,
                v,
            )
        },
    );
    // The manual probe consumes only the response headers, including for an SSE response.
    drop(response);
    let stamp = now.to_rfc3339_opts(SecondsFormat::Secs, true);
    let snapshot = report.snapshot.get_or_insert_with(|| {
        serde_json::Map::from_iter([
            ("headers_observed".into(), false.into()),
            ("updated_at".into(), stamp.clone().into()),
            ("status_code".into(), status.as_u16().into()),
            ("model".into(), MODEL.into()),
        ])
    });
    snapshot.insert("observation_source".into(), "active_probe".into());
    snapshot.insert("last_probe_at".into(), stamp.into());
    let observed = snapshot.get("headers_observed").and_then(Value::as_bool) == Some(true);
    let changes = report.changes(true, &before.fields, previous.0.zip(previous.1));
    let snapshot = Value::Object(changes.snapshot.expect("explicit active probe observation"));
    let save = (status.as_u16() < 400 || status == StatusCode::TOO_MANY_REQUESTS)
        && (observed || status == StatusCode::OK);
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    authorize(&mut tx, actor).await?;
    let mut current = Source::load(store, &mut tx, actor, id).await?;
    let default = crate::settings::grok::default_endpoint(&mut tx).await?;
    if current.responses_url(store, default)? != url
        || current.version() != before.version()
        || current.fields.extra.as_ref().and_then(|e| e.get(SNAPSHOT))
            != before.fields.extra.as_ref().and_then(|e| e.get(SNAPSHOT))
    {
        return Err(CHANGED);
    }
    let current_limit = limit(&mut tx, id).await?;
    let clear = changes.clear_rate && current_limit == previous;
    let extend = changes
        .rate
        .filter(|end| current_limit.1.is_none_or(|old| *end > old));
    let stored=async {
        if clear || extend.is_some() {
            sqlx::query("UPDATE upstream_account_data SET rate_limited_at=?,rate_limit_reset_at=? WHERE account_id=?")
                .bind(extend.map(|_|now.timestamp())).bind(extend).bind(id).execute(&mut *tx).await?;
        }
        if save {
            current.fields.extra.get_or_insert_with(Default::default).insert(SNAPSHOT.into(),snapshot.clone());
            save_fields(store,&mut tx,id,&current.fields).await?;
        } else if clear || extend.is_some() {
            record_change(&mut tx,id).await?;
        }
        tx.commit().await?;
        Ok::<_,Error>(())
    }.await;
    if status.as_u16() >= 400 && status != StatusCode::TOO_MANY_REQUESTS {
        return Err(Error::GrokQuotaProbeRejected(status.as_u16()));
    }
    Ok(
        json!({"source":"active_probe","model":MODEL,"snapshot":snapshot,
        "status_code":status.as_u16(),"headers_observed":observed,"reset_supported":false,
        "fetched_at":now.timestamp(),"persisted":save && stored.is_ok()}),
    )
}
