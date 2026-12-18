use super::*;
use crate::auth::scoped::ScopedPermission::OpsRead;
use crate::settings::{cooldown::bad, ok};
use axum::extract::RawQuery;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum View {
    Availability,
    Accounts,
    Users,
}
pub(super) async fn read(
    Extension(view): Extension<View>,
    State(store): State<Store>,
    credential: AdminCredential,
    RawQuery(raw): RawQuery,
) -> Result<Response, Error> {
    let mut tx = store.0.begin().await?;
    if let Err(resp) = authorize(&store, &credential, &mut tx, OpsRead, false).await? {
        return Ok(resp);
    }
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    let realtime = read_raw(&mut tx, panel::REALTIME).await?;
    if !panel::enabled(realtime.as_deref().unwrap_or("")) {
        let data = if view == View::Users {
            json!({"enabled":false,"timestamp":now,"user":{}})
        } else {
            json!({"enabled":false,"timestamp":now,"platform":{},"group":{},"account":{}})
        };
        return Ok(ok(data).into_response());
    }
    use crate::accounts::ops_stats;
    if view == View::Users {
        let data = ops_stats::concurrency::users(&store, &mut tx, now).await?;
        tx.commit().await?;
        return Ok(ok(data).into_response());
    }
    let params = form_urlencoded::parse(raw.as_deref().unwrap_or("").as_bytes());
    let first = |name| {
        params
            .clone()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.trim().to_owned())
            .unwrap_or_default()
    };
    let group = first("group_id");
    let group = if group.is_empty() {
        None
    } else {
        let Some(id) = parse_id(&group) else {
            return Ok(bad("Invalid group_id"));
        };
        Some(id)
    };
    let platform = first("platform");
    let data = if view == View::Availability {
        ops_stats::dashboard(&store, &mut tx, &platform, group.as_deref(), now).await?
    } else {
        ops_stats::concurrency::accounts(&store, &mut tx, &platform, group.as_deref(), now).await?
    };
    tx.commit().await?;
    Ok(ok(data).into_response())
}
