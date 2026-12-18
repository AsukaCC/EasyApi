use super::{AdminCredential, Error, ScopedPermission, recovery};
use crate::{Store, proxies};
use axum::{
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    response::{Response, Result as HttpResult},
};
use serde_json::{Value, json};

async fn reset(store: &Store, actor: &AdminCredential, ids: Vec<String>) -> HttpResult<Value> {
    // A batch of only malformed IDs still requires current authorization after decoding.
    let mut tx = store.0.begin().await.map_err(Error::from)?;
    super::write_policy_on(&mut tx, actor, ScopedPermission::FullAccess).await?;
    tx.commit().await.map_err(Error::from)?;
    let total = ids.len();
    let mut errors = Vec::new();
    for raw in ids {
        let message = if let Some(id) = proxies::database_uuid(&raw) {
            let id = id.to_string();
            match super::write_batch_item(store, actor, async |db| {
                recovery::change_on(db, store, &id, recovery::Action::ClearError).await
            })
            .await?
            {
                Ok(()) => continue,
                Err(Error::AccountNotFound) => {
                    r#"error: code=404 reason="ACCOUNT_NOT_FOUND" message="account not found" metadata=map[]"#
                }
                Err(Error::Storage) => "Account or proxy storage unavailable",
                Err(e) => return Err(e.into()),
            }
        } else {
            "invalid input syntax for type uuid"
        };
        errors.push(json!({"account_id":raw,"error":message}));
    }
    let failed = errors.len();
    Ok(
        json!({"total":total,"success":total-failed,"failed":failed,"errors":(!errors.is_empty()).then_some(errors)}),
    )
}

pub(super) async fn handle(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Bytes, BytesRejection>,
) -> HttpResult<Response> {
    let ids = super::batch_ids::parse(&proxies::body_bytes(body)?)?;
    Ok(proxies::success(reset(&store, &actor, ids).await?))
}
