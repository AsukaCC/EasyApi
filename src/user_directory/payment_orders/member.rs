use super::archive::{Actor, archive_on};
use super::*;

pub(super) async fn subject(
    store: &Store,
    db: &mut SqliteConnection,
    h: &HeaderMap,
) -> Result<String> {
    Ok(payment_owner_role(store, db, h).await?.0)
}

pub(crate) async fn payment_owner_role(
    store: &Store,
    db: &mut SqliteConnection,
    h: &HeaderMap,
) -> Result<(String, String)> {
    let (id, role) = store.panel_owner_role_on(db, h).await?;
    if role != "admin" {
        // Keep installation and legacy access checks independent of the current
        // checkout methods. Existing orders remain accessible to their owners.
        let access = sqlx::query_scalar::<_, Option<bool>>(
            "SELECT CASE WHEN i.native_dispatch=1 THEN 0 ELSE p.admin_only END
             FROM payment_feature_flags f JOIN installation i ON i.singleton=1
             LEFT JOIN certified_payment_config c ON c.singleton=i.singleton
             LEFT JOIN legacy_payment_access_policy p USING(singleton,source_id)",
        )
        .fetch_optional(&mut *db)
        .await?;
        match access.flatten() {
            Some(true) => return Err(crate::auth::Error::BackendSelfService.into()),
            Some(false) => (),
            None => return Err(Error::PaymentConfigUnproven),
        }
    }
    Ok((id, role))
}

pub(super) fn parse_id(raw: &str) -> Result<String> {
    order_id(raw).map_err(|_| Error::Protected("", "Invalid order ID"))
}

pub(in crate::user_directory) async fn list(
    State(store): State<Store>,
    h: HeaderMap,
    RawQuery(raw): RawQuery,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let owner = subject(&store, &mut tx, &h).await?;
    available(&mut tx).await?;
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let data = list_on(&store, &mut tx, &p, Some(&owner)).await?;
    tx.commit().await?;
    Ok(success(data))
}

pub(in crate::user_directory) async fn detail(
    State(store): State<Store>,
    Path(raw): Path<String>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let owner = subject(&store, &mut tx, &h).await?;
    let id = parse_id(&raw)?;
    available(&mut tx).await?;
    let dto = read_on(&store, &mut tx, &id, &owner).await?;
    tx.commit().await?;
    Ok(success(dto))
}

pub(super) async fn read_on(
    store: &Store,
    db: &mut SqliteConnection,
    id: &str,
    owner: &str,
) -> Result<Value> {
    let row = sqlx::query_as::<_, Record>("SELECT * FROM current_payment_orders WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Error::OrderNotFound)?;
    row.member_dto(store, owner)
}

async fn check_owner(db: &mut SqliteConnection, id: &str, owner: &str) -> Result<()> {
    let parent: String = sqlx::query_scalar("SELECT parent FROM visible_payment_orders WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(Error::OrderNotFound)?;
    if parent != owner {
        return Err(Error::OtherOrder);
    }
    Ok(())
}

pub(in crate::user_directory) async fn archive(
    State(store): State<Store>,
    Path(raw): Path<String>,
    h: HeaderMap,
) -> Result<Response> {
    let id = {
        let mut tx = store.0.begin().await?;
        let owner = subject(&store, &mut tx, &h).await?;
        let id = parse_id(&raw)?;
        available(&mut tx).await?;
        check_owner(&mut tx, &id, &owner).await?;
        tx.commit().await?;
        id
    };
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let owner = subject(&store, &mut tx, &h).await?;
    available(&mut tx).await?;
    archive_on(&store, &mut tx, &id, Actor::Owner(&owner)).await?;
    tx.commit().await?;
    Ok(success(json!({"message":"order deleted"})))
}

pub(in crate::user_directory) async fn providers(
    State(store): State<Store>,
    h: HeaderMap,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    subject(&store, &mut tx, &h).await?;
    let data = providers_on(&mut tx).await?;
    tx.commit().await?;
    Ok(success(data))
}

async fn providers_on(db: &mut SqliteConnection) -> Result<Value> {
    let native:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1) AND NOT EXISTS(SELECT 1 FROM legacy_payment_config) AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest) AND NOT EXISTS(SELECT 1 FROM refund_provider_manifest) AND NOT EXISTS(SELECT 1 FROM refund_provider_directory)").fetch_one(&mut *db).await?;
    let mut all = Vec::new();
    let mut direct = Vec::new();
    if !native {
        let counts:(i64,i64)=sqlx::query_as("SELECT m.providers,m.direct FROM refund_provider_manifest m JOIN certified_payment_config c USING(singleton,source_id)").fetch_optional(&mut *db).await?.ok_or(Error::RefundProvidersUnproven)?;
        for (id, enabled) in sqlx::query_as::<_, (String, bool)>(
            "SELECT id,allow_user_refund FROM refund_provider_directory ORDER BY id",
        )
        .fetch_all(&mut *db)
        .await?
        {
            if enabled {
                direct.push(id.clone())
            }
            all.push(id);
        }
        if (all.len() as i64, direct.len() as i64) != counts {
            return Err(Error::RefundProvidersUnproven);
        }
        let removed = crate::user_directory::provider_directory::removed_ids(db).await?;
        all.retain(|id| !removed.contains(id));
        direct.retain(|id| !removed.contains(id));
    }
    for (id, allow) in sqlx::query_as::<_, (String, bool)>(
        "SELECT id,allow_user_refund FROM managed_payment_providers WHERE refund_enabled=1",
    )
    .fetch_all(&mut *db)
    .await?
    {
        if allow {
            direct.push(id.clone());
        }
        all.push(id);
    }
    direct.sort();
    all.sort();
    Ok(json!({"provider_instance_ids":direct,"refund_enabled_provider_instance_ids":all}))
}
