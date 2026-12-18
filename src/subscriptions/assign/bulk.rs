use super::*;

async fn one(
    store: &Store,
    credential: &AdminCredential,
    input: &Request,
    zone: Tz,
) -> Result<Grant> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let access = authorize(&mut tx, credential).await?;
    let granted = grant(&mut tx, &access, input, zone, Source::Bulk).await?;
    tx.commit().await?;
    Ok(granted)
}

fn item_message(err: Error) -> String {
    match err {
        Error::Rejected(code, reason, msg) => {
            let prefix = if reason == "GROUP_NOT_FOUND" {
                "group not found: "
            } else {
                ""
            };
            format!(
                "{prefix}error: code={} reason={reason:?} message={msg:?} metadata=map[]",
                code.as_u16()
            )
        }
        Error::Unproven => "Subscription history has not been verified".into(),
        Error::Auth(_) => "Admin access is no longer available".into(),
        Error::Internal => "internal error".into(),
        _ => "Subscriptions temporarily unavailable".into(),
    }
}

pub(in crate::subscriptions) async fn handler(
    State((store, zone)): State<(Store, Tz)>,
    credential: AdminCredential,
    body: Bytes,
) -> Result<Json<Value>> {
    {
        let mut tx = store.0.begin().await?;
        authorize(&mut tx, &credential).await?;
        tx.commit().await?;
    }
    let Input { mut grant, ids } = Input::<true>::parse(&body)?;
    let total = ids.len();
    let mut subscriptions = Vec::new();
    let mut errors = Vec::new();
    let mut statuses = serde_json::Map::new();
    // Results count occurrences; only the statuses map uses last-write-wins for the raw ID.
    for id in ids {
        grant.user_id = canonical(&id);
        let status = match one(&store, &credential, &grant, zone).await {
            Ok(Grant::Direct(row)) => {
                subscriptions.push(row);
                "created"
            }
            Ok(Grant::Pending(_)) => "pending",
            Err(e) => {
                errors.push(format!("user {id}: {}", item_message(e)));
                "failed"
            }
        };
        statuses.insert(id, Value::from(status));
    }
    Ok(ok(
        json!({"success_count":total-errors.len(),"created_count":subscriptions.len(),"reused_count":0,"failed_count":errors.len(),"subscriptions":subscriptions,"errors":errors,"statuses":statuses}),
    ))
}
