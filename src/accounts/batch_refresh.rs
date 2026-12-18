use super::{Error, FullAdmin, Result, batch_ids, refresh};
use crate::{Store, proxies};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::StatusCode,
    response::{Response, Result as HttpResult},
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::collections::HashSet;

async fn existing(store: &Store, admin: &FullAdmin, ids: &[String]) -> Result<HashSet<String>> {
    let mut tx = store.0.begin().await?;
    admin.authorize_write(&mut tx).await?;
    // PostgreSQL casts nonempty IDs before evaluating the IN predicate. The Go
    // repository then looks up each original spelling in its canonical-ID map.
    if ids
        .iter()
        .any(|raw| !raw.is_empty() && proxies::database_uuid(raw).is_none())
    {
        return Err(Error::ProxyFailure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "",
            "internal server error",
        ));
    }
    let rows = sqlx::query_scalar::<_, String>(
        "SELECT id FROM managed_upstream_accounts
        WHERE deleted_at IS NULL AND id IN (SELECT value FROM json_each(?))",
    )
    .bind(json!(ids).to_string())
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(rows.into_iter().collect())
}

fn message(error: Error) -> Result<String> {
    match error {
        Error::ProxyFailure(_, "", msg) | Error::Bad(msg) => Ok(msg.into()),
        Error::ProxyFailure(status, reason, msg) => Ok(format!(
            "error: code={} reason={reason:?} message={msg:?} metadata=map[]",
            status.as_u16()
        )),
        Error::AccountNotFound => Ok("account not found".into()),
        Error::Storage => Ok("Account or proxy storage unavailable".into()),
        other => Err(other),
    }
}

async fn apply(store: &Store, admin: &FullAdmin, ids: Vec<String>) -> Result<Value> {
    let mut found = existing(store, admin, &ids).await?;
    let total = ids.len();
    let mut errors: Vec<_> = ids
        .iter()
        .filter(|id| !found.contains(*id))
        .map(|id| json!({"account_id":id,"error":"account not found"}))
        .collect();
    let selected: Vec<_> = ids.into_iter().filter(|id| found.remove(id)).collect();
    let mut pending = stream::iter(selected)
        .map(|id| async move {
            let result = refresh::run(store, admin, &id).await;
            (id, result)
        })
        .buffer_unordered(10);
    let mut success = 0;
    let mut warnings = Vec::new();
    while let Some((id, result)) = pending.next().await {
        match result {
            Ok(reply) => {
                success += 1;
                if let Some(warning) = reply.get("warning").and_then(Value::as_str) {
                    warnings.push(json!({"account_id":id,"warning":warning}));
                }
            }
            Err(error) => errors.push(json!({"account_id":id,"error":message(error)?})),
        }
    }
    Ok(
        json!({"total":total,"success":success,"failed":errors.len(),
        "errors":(!errors.is_empty()).then_some(errors),"warnings":(!warnings.is_empty()).then_some(warnings)}),
    )
}

pub(super) async fn handle(
    State(store): State<Store>,
    admin: FullAdmin,
    body: std::result::Result<Bytes, BytesRejection>,
) -> HttpResult<Response> {
    let ids = batch_ids::parse(&proxies::body_bytes(body)?)?;
    let result = apply(&store, &admin, ids).await?;
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    admin.authorize_write(&mut tx).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(proxies::success(result))
}
