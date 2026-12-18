use super::*;
use axum::{body::Bytes, extract::Path};
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;

#[derive(Default)]
pub(super) struct Input {
    pub(super) daily: bool,
    pub(super) weekly: bool,
    pub(super) monthly: bool,
}

// Go matches field names without case, ignores unknown fields, and a JSON null
// does not overwrite a bool that was already decoded (including on duplicate keys).
impl<'de> Deserialize<'de> for Input {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Input;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a quota reset object")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Input, M::Error> {
                let mut input = Input::default();
                while let Some(k) = map.next_key::<String>()? {
                    let field = match k.to_ascii_lowercase().as_str() {
                        "daily" => &mut input.daily,
                        "weekly" => &mut input.weekly,
                        "monthly" => &mut input.monthly,
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                            continue;
                        }
                    };
                    if let Some(value) = map.next_value::<Option<bool>>()? {
                        *field = value;
                    }
                }
                Ok(input)
            }
        }
        d.deserialize_map(Fields)
    }
}

pub(super) async fn handler(
    State((store, zone)): State<(Store, Tz)>,
    credential: crate::auth::scoped::AdminCredential,
    Path(raw): Path<String>,
    body: Bytes,
) -> Result<Json<Value>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let access = admin::authorize_mutation(
        &mut tx,
        &credential,
        crate::auth::scoped::ScopedPermission::SubscriptionReset,
    )
    .await?;
    repo::policy(&mut tx, true, true).await?;
    let id = admin::canonical(&raw).ok_or(Error::InvalidId)?;
    let input = serde_json::from_slice::<Option<Input>>(&body)
        .map_err(|_| {
            Error::BadRequest("Invalid request: expected a JSON object with boolean quota fields")
        })?
        .unwrap_or_default();
    if !input.daily && !input.weekly && !input.monthly {
        return Err(Error::BadRequest(
            "At least one of 'daily', 'weekly', or 'monthly' must be true",
        ));
    }
    let data = apply(&mut tx, &id, input, zone, access.projection).await?;
    tx.commit().await?;
    Ok(ok(data))
}

pub(super) async fn apply(
    db: &mut SqliteConnection,
    id: &str,
    input: Input,
    zone: Tz,
    projection: admin::Projection,
) -> Result<Value> {
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let now_us = now.timestamp_micros();
    let daily_start = crate::usage_history::midnight(now.with_timezone(&zone).date_naive(), zone);
    let changed = sqlx::query(
        "UPDATE user_subscriptions SET
            daily_usage=CASE WHEN ?1 THEN '0' ELSE daily_usage END,
            daily_window_start_us=CASE WHEN ?1 THEN ?2 ELSE daily_window_start_us END,
            weekly_usage=CASE WHEN ?3 THEN '0' ELSE weekly_usage END,
            weekly_window_start_us=CASE WHEN ?3 THEN ?4 ELSE weekly_window_start_us END,
            monthly_usage=CASE WHEN ?5 THEN '0' ELSE monthly_usage END,
            monthly_window_start_us=CASE WHEN ?5 THEN ?4 ELSE monthly_window_start_us END,
            updated_at_us=?4
         WHERE id=?6 AND deleted_at IS NULL",
    )
    .bind(input.daily)
    .bind(daily_start)
    .bind(input.weekly)
    .bind(now_us)
    .bind(input.monthly)
    .bind(id)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(admin::NOT_FOUND);
    }

    admin::read_detail(db, id, zone, projection).await
}
