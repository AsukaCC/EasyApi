use super::*;
use crate::accounts::fingerprint::{Actor, private};
use crate::{accounts::models::fingerprint as picker, personal_keys::fingerprint::selected};
use axum::{Json, extract::rejection::JsonRejection};

#[derive(Default, Deserialize)]
#[serde(default)]
pub(in crate::accounts::fingerprint) struct Input {
    enabled: bool,
    options: Options,
    time_window: Option<Window>,
    tests_per_day: i64,
}

pub(in crate::accounts::fingerprint) async fn put(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
    Extension(zone): Extension<Tz>,
    body: std::result::Result<Json<Input>, JsonRejection>,
) -> Result<Response> {
    let id = crate::accounts::account_id(&raw).map_err(|_| Error::Bad("Invalid account ID"))?;
    let Json(input) = body.map_err(|_| Error::Bad("Invalid schedule"))?;
    let mut window = input.time_window.unwrap_or_else(|| Window::full_day(zone));
    if window.timezone.is_empty() {
        window.timezone = zone.to_string()
    }
    window.zone()?;
    let count = if input.tests_per_day == 0 {
        i64::from(window.end_hour - window.start_hour)
    } else {
        input.tests_per_day
    };
    let next = window.next(crate::accounts::fingerprint::now(), count)?;
    let mut options = input.options;
    let editor = Actor::ScheduleEditor(&actor);
    let catalog = if input.enabled {
        let mut tx = store.0.begin().await.map_err(Error::from)?;
        editor
            .owner(&mut tx, &id, crate::accounts::fingerprint::now(), true)
            .await?;
        tx.commit().await.map_err(Error::from)?;
        options.model_id = options.model_id.trim().to_owned();
        let catalog = picker::catalog(
            &store,
            editor,
            &id,
            &options.api_key_id,
            Some((&options.model_id, &options.protocol)),
        )
        .await?;
        options.validate(&catalog)?;
        Some(catalog)
    } else {
        None
    };
    let mut tx = store
        .0
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(Error::from)?;
    let owner = editor
        .owner(&mut tx, &id, crate::accounts::fingerprint::now(), true)
        .await?;
    if let Some(catalog) = catalog {
        selected(
            &mut tx,
            &owner,
            &id,
            &options.api_key_id,
            crate::accounts::fingerprint::now(),
        )
        .await?;
        catalog.recheck(&mut tx, &id).await?;
    }
    let stored = Stored {
        options,
        time_window: Some(window),
        tests_per_day: count,
    };
    persist(&mut tx, &store, &id, &owner, input.enabled, &stored, next).await?;
    tx.commit().await.map_err(Error::from)?;
    Ok(private(
        json!({"account_id":id,"enabled":input.enabled,"options":stored.options,"time_window":stored.time_window,"tests_per_day":count,"next_run_at":next}),
    ))
}

async fn persist(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    owner: &str,
    enabled: bool,
    stored: &Stored,
    next: DateTime<Utc>,
) -> crate::accounts::Result<()> {
    let existing: Option<Option<String>> = sqlx::query_scalar(
        "SELECT s.id FROM managed_upstream_accounts a
         LEFT JOIN model_fingerprint_schedules s ON s.account_id=a.id
         WHERE a.id=? AND a.deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?;
    let row = existing
        .ok_or(Error::AccountNotFound)?
        .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
    let bytes = zeroize::Zeroizing::new(serde_json::to_vec(stored).map_err(|_| Error::Storage)?);
    let blob = crypto::seal_bytes(&store.1, &context(&row), &bytes)?;
    sqlx::query("INSERT INTO model_fingerprint_schedules(id,account_id,user_id,enabled,options,next_run_us)
        VALUES(?,?,?,?,?,?) ON CONFLICT(account_id) DO UPDATE SET user_id=excluded.user_id,enabled=excluded.enabled,options=excluded.options,next_run_us=excluded.next_run_us")
        .bind(row).bind(id).bind(owner).bind(enabled).bind(blob).bind(next.timestamp_micros()).execute(db).await?;
    Ok(())
}
