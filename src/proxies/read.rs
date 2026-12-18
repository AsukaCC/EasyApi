use super::{ListQuery, proxy_id, repo, success};
use crate::{
    Store,
    auth::{
        Error,
        scoped::{AdminCredential, ScopedPermission},
    },
};
use axum::{
    extract::{Path, Query, State},
    http::Uri,
    response::{Response, Result},
};
use sqlx::{Sqlite, Transaction};

mod candidates;

async fn transaction(
    store: &Store,
    actor: &AdminCredential,
) -> Result<(Transaction<'static, Sqlite>, bool)> {
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    let (_, reader) = actor
        .access_on(&mut tx, ScopedPermission::ProxyRead)
        .await?;
    Ok((tx, reader.restricted))
}

pub(super) async fn list(
    State(store): State<Store>,
    actor: AdminCredential,
    uri: Uri,
) -> Result<Response> {
    let (mut tx, restricted) = transaction(&store, &actor).await?;
    let all = uri.path().ends_with("/all");
    let response = if restricted || all {
        let Query(pairs) = Query::<Vec<(String, String)>>::try_from_uri(&uri)?;
        if restricted {
            candidates::list(&mut tx, &pairs, all).await?
        } else {
            let counted = pairs
                .iter()
                .find(|(k, _)| k == "with_count")
                .is_some_and(|(_, v)| v == "true");
            success(repo::active_choices(&store, &mut tx, counted).await?)
        }
    } else {
        let Query(q) = Query::<ListQuery>::try_from_uri(&uri)?;
        success(repo::list(&store, &mut tx, q).await?)
    };
    tx.commit().await.map_err(Error::from)?;
    Ok(response)
}

pub(super) async fn detail(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response> {
    let (mut tx, restricted) = transaction(&store, &actor).await?;
    let item = if restricted {
        candidates::detail(&mut tx, &raw).await?
    } else {
        repo::load(&mut tx, &proxy_id(&raw)?)
            .await?
            .view(&store.1)?
    };
    tx.commit().await.map_err(Error::from)?;
    Ok(success(item))
}
