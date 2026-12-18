use crate::{
    Store,
    auth::{Error, scoped::AdminReader},
    wallet::Amount,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

#[derive(sqlx::FromRow)]
struct Run {
    id: String,
    status: String,
    inviter_points: String,
    inviter_validity_days: i64,
    invitee_points: String,
    invitee_validity_days: i64,
    eligible_relations: i64,
    processed_relations: i64,
    inviter_grants: i64,
    invitee_grants: i64,
    inviter_points_granted: String,
    invitee_points_granted: String,
    error_message: String,
    created_us: i64,
    started_us: Option<i64>,
    completed_us: Option<i64>,
    updated_us: i64,
}

pub(super) fn timestamp(us: i64) -> Result<String, Error> {
    let dt = chrono::DateTime::from_timestamp_micros(us).ok_or(Error::Unavailable)?;
    let base = dt.format("%Y-%m-%dT%H:%M:%S").to_string();
    let fraction = format!("{:06}", dt.timestamp_subsec_micros());
    let fraction = fraction.trim_end_matches('0');
    Ok(if fraction.is_empty() {
        format!("{base}Z")
    } else {
        format!("{base}.{fraction}Z")
    })
}

impl Run {
    fn response(self) -> Result<Value, Error> {
        let number = |value: &str| {
            Amount::canonical(value)
                .map(Amount::number)
                .ok_or(Error::Unavailable)
        };
        let mut data = json!({
            "id":self.id,"status":self.status,
            "config":{"inviter_points":number(&self.inviter_points)?,"inviter_validity_days":self.inviter_validity_days,
                      "invitee_points":number(&self.invitee_points)?,"invitee_validity_days":self.invitee_validity_days},
            "eligible_relations":self.eligible_relations,"processed_relations":self.processed_relations,
            "inviter_grants":self.inviter_grants,"invitee_grants":self.invitee_grants,
            "inviter_points_granted":number(&self.inviter_points_granted)?,"invitee_points_granted":number(&self.invitee_points_granted)?,
            "created_at":timestamp(self.created_us)?,"updated_at":timestamp(self.updated_us)?
        });
        if let Some(start) = self.started_us {
            data["started_at"] = json!(timestamp(start)?);
        }
        if let Some(end) = self.completed_us {
            data["completed_at"] = json!(timestamp(end)?);
        }
        if !self.error_message.is_empty() {
            data["error_message"] = json!(self.error_message);
        }
        Ok(data)
    }
}

pub(super) async fn read(db: &mut SqliteConnection, id: &str) -> Result<Option<Value>, Error> {
    let run:Option<Run>=sqlx::query_as("SELECT id,status,inviter_points,inviter_validity_days,invitee_points,invitee_validity_days,eligible_relations,processed_relations,inviter_grants,invitee_grants,inviter_points_granted,invitee_points_granted,error_message,created_us,started_us,completed_us,updated_us FROM affiliate_reward_backfill_runs WHERE id=?")
        .bind(id).fetch_optional(db).await?;
    run.map(Run::response).transpose()
}

pub(super) async fn detail(
    State(store): State<Store>,
    axum::Extension(workers): axum::Extension<super::worker::Workers>,
    _: AdminReader,
    Path(id): Path<String>,
) -> Result<Response, Error> {
    let id = id.trim();
    if id.is_empty() {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"code":400,"message":"Invalid backfill id"})),
        )
            .into_response());
    }
    let Some(data) = read(&mut *store.0.acquire().await?, id).await? else {
        return Ok((StatusCode::NOT_FOUND,Json(json!({"code":404,"reason":"AFFILIATE_BACKFILL_NOT_FOUND","message":"affiliate reward backfill not found"}))).into_response());
    };
    if matches!(data["status"].as_str(), Some("pending" | "running")) {
        workers.resume(store, id.to_owned()).await;
    }
    Ok(Json(json!({"code":0,"message":"success","data":data})).into_response())
}
