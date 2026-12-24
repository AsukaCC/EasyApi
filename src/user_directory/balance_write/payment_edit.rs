use super::{
    AdminCredential, Error, Result, ScopedPermission, Store, policy::config_snapshot, success,
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    response::Response,
};
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;
mod fields;
pub(crate) use fields::Patch;

pub(crate) async fn panel(db: &mut SqliteConnection) -> Result<Map<String, Value>> {
    let ready: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM payment_feature_flags, wallet_recharge_policy)",
    )
    .fetch_one(&mut *db)
    .await?;
    if !ready {
        return Ok(Map::new());
    }
    match config_snapshot(db).await {
        Ok((inputs, cfg)) => Ok(fields::panel_values(&inputs, &cfg)),
        Err(Error::WalletPolicyUnavailable) => Ok(Map::new()),
        Err(e) => Err(e),
    }
}

pub(crate) async fn save(db: &mut SqliteConnection, patch: &Patch) -> Result<()> {
    config_snapshot(db).await?;
    for (name, value) in &patch.values {
        sqlx::query("INSERT INTO payment_config_overrides(scope,name,value) VALUES((SELECT scope FROM payment_feature_flags),?,?)
            ON CONFLICT(scope,name) DO UPDATE SET value=excluded.value")
            .bind(name).bind(value).execute(&mut *db).await?;
    }
    if let Some(tiers) = patch.values.get("recharge_bonus_percent_tiers") {
        sqlx::query("UPDATE wallet_recharge_policy SET tiers=? WHERE singleton=1")
            .bind(tiers)
            .execute(db)
            .await?;
    }
    Ok(())
}

pub(crate) async fn update(
    State(store): State<Store>,
    credential: AdminCredential,
    body: std::result::Result<Json<Option<Map<String, Value>>>, JsonRejection>,
) -> Result<Response> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let actor = credential
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &actor).await? {
        return Err(Error::Compliance);
    }
    let invalid = || Error::Protected("", "Invalid request: invalid payment configuration");
    let mut input = body.map_err(|_| invalid())?.0.unwrap_or_default();
    // Ignore the legacy master switch sent by older payment forms.
    input.remove("enabled");
    let patch = Patch::parse(&mut input, false)?;
    save(&mut tx, &patch).await?;
    tx.commit().await?;
    Ok(success(json!({"message":"updated"})))
}
