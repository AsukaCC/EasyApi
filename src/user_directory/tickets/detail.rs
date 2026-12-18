use super::*;
use axum::{Json, extract::rejection::JsonRejection};
use chrono::{DateTime, Utc};
use serde::Deserialize;

pub(super) async fn load(
    db: &mut SqliteConnection,
    id: &str,
    viewer: &str,
    admin: bool,
) -> Result<Value> {
    let raw: String =
        sqlx::query_scalar("SELECT document FROM support_tickets WHERE id=? AND (? OR user_id=?)")
            .bind(id)
            .bind(admin)
            .bind(viewer)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(Error::OrderCreate(
                StatusCode::NOT_FOUND,
                "SUPPORT_TICKET_NOT_FOUND",
                "support ticket not found",
            ))?;
    history_ready(db).await?;
    serde_json::from_str(&raw).map_err(|_| Error::Data)
}

pub(super) async fn history_ready(db: &mut SqliteConnection) -> Result<()> {
    let ready:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1 OR EXISTS(SELECT 1 FROM support_ticket_import WHERE messages IS NOT NULL AND refunds IS NOT NULL))")
        .fetch_one(db).await?;
    if !ready {
        return Err(Error::OrderCreate(
            StatusCode::SERVICE_UNAVAILABLE,
            "SUPPORT_TICKET_HISTORY_UNAVAILABLE",
            "support ticket messages have not been reconciled",
        ));
    }
    Ok(())
}

fn terminal(ticket: &Value) -> bool {
    matches!(
        ticket["status"].as_str(),
        Some("RESOLVED" | "CANCELLED" | "CLOSED")
    )
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Cancel,
    Close,
    Reopen,
}

impl Action {
    fn allowed(self, ticket: &Value, now: DateTime<Utc>) -> bool {
        match self {
            Self::Cancel => {
                ticket["status"] == "PENDING_ADMIN" && ticket["last_admin_activity_at"].is_null()
            }
            Self::Close => ticket["status"] == "RESOLVED" || ticket["status"] == "PENDING_USER",
            Self::Reopen => {
                ticket["status"] == "RESOLVED"
                    && ticket["reopen_count"].as_i64().unwrap_or(0) == 0
                    && ticket["resolved_at"]
                        .as_str()
                        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                        .is_some_and(|t| t >= now - chrono::Duration::days(7))
            }
        }
    }
}

pub(super) async fn render(
    store: &Store,
    db: &mut SqliteConnection,
    ticket: Value,
    admin: bool,
) -> Result<Value> {
    let id = ticket["id"].as_str().ok_or(Error::Data)?;
    let raws: Vec<String> = sqlx::query_scalar(
        "SELECT document FROM support_ticket_messages WHERE ticket_id=? ORDER BY created_us,id",
    )
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
    let messages = raws
        .iter()
        .map(|s| serde_json::from_str::<Value>(s))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| Error::Data)?;
    let active = !terminal(&ticket);
    let pending = ticket["status"] == "PENDING_ADMIN";
    let refund = ticket["category"] == "REFUND";
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let permissions = json!({"can_reply":active,"can_cancel":!admin && Action::Cancel.allowed(&ticket,now),
        "can_close":!admin && Action::Close.allowed(&ticket,now),"can_reopen":!admin && Action::Reopen.allowed(&ticket,now),
        "can_review_refund":admin&&refund&&active&&ticket["refund_decision"]=="PENDING",
        "can_retry_refund":admin&&refund&&pending&&ticket["refund_decision"]=="APPROVED"&&!ticket["approved_principal_amount"].is_null()});
    let mut out = json!({"ticket":ticket,"permissions":permissions,"messages":messages});
    if admin
        && let Some((id, email, name)) = sqlx::query_as::<_, (String, String, String)>(
            "SELECT id,email,username FROM users WHERE id=? AND deleted_at IS NULL",
        )
        .bind(ticket["user_id"].as_str())
        .fetch_optional(&mut *db)
        .await?
    {
        out["user"] = json!({"id":id,"email":email,"username":name});
    }
    if let Some(refund) = ticket["refund_id"].as_str()
        && let Some(data) =
            super::super::payment_orders::refund_detail::for_ticket(store, db, &ticket, refund)
                .await?
    {
        out["refund"] = data;
    }
    Ok(out)
}

pub(super) async fn get(
    State(store): State<Store>,
    h: HeaderMap,
    Path(id): Path<String>,
    admin: bool,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    let who = reader(&store, &mut tx, &h, admin).await?;
    let ticket = load(&mut tx, id.trim(), &who, admin).await?;
    Ok(success(render(&store, &mut tx, ticket, admin).await?))
}

#[derive(Deserialize)]
pub(super) struct Reply {
    #[serde(default)]
    message: String,
}

pub(super) async fn reply(
    State(store): State<Store>,
    h: HeaderMap,
    Path(raw): Path<String>,
    body: std::result::Result<Json<Reply>, JsonRejection>,
    admin: bool,
) -> Result<Response> {
    let id = raw.trim();
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let who = reader(&store, &mut tx, &h, admin).await?;
    let Json(input) = body.map_err(|_| Error::Protected("", "Invalid request"))?;
    let text = input.message.trim();
    if text.is_empty() || text.chars().count() > 4000 {
        return Err(Error::Protected(
            "INVALID_TICKET_MESSAGE",
            "message is required and must be at most 4000 characters",
        ));
    }
    let mut ticket = load(&mut tx, id, &who, admin).await?;
    if terminal(&ticket) {
        return Err(Error::OrderCreate(
            StatusCode::CONFLICT,
            "SUPPORT_TICKET_STATE_CONFLICT",
            "ticket cannot receive replies in its current state",
        ));
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let message = json!({"author_id":who,"author_role":if admin{"ADMIN"}else{"USER"},"kind":"COMMENT","body":text});
    append_message(&mut tx, id, message, now).await?;
    ticket["status"] = if admin {
        "PENDING_USER"
    } else {
        "PENDING_ADMIN"
    }
    .into();
    save_activity(&mut tx, id, &mut ticket, admin, now).await?;
    let detail = render(&store, &mut tx, ticket, admin).await?;
    tx.commit().await?;
    Ok(success(detail))
}

pub(in crate::user_directory) async fn append_message(
    db: &mut SqliteConnection,
    id: &str,
    mut message: Value,
    now: DateTime<Utc>,
) -> Result<()> {
    let message_id = uuid::Uuid::now_v7().to_string();
    message["id"] = json!(message_id);
    message["ticket_id"] = json!(id);
    message["created_at"] = json!(now);
    if message.get("event_data").is_none() {
        message["event_data"] = "{}".into();
    }
    sqlx::query(
        "INSERT INTO support_ticket_messages(id,ticket_id,document,created_us) VALUES(?,?,?,?)",
    )
    .bind(message_id)
    .bind(id)
    .bind(message.to_string())
    .bind(now.timestamp_micros())
    .execute(db)
    .await?;
    Ok(())
}

pub(in crate::user_directory) async fn save_activity(
    db: &mut SqliteConnection,
    id: &str,
    ticket: &mut Value,
    admin: bool,
    now: DateTime<Utc>,
) -> Result<()> {
    ticket["updated_at"] = json!(now);
    ticket[if admin {
        "last_admin_activity_at"
    } else {
        "last_user_activity_at"
    }] = json!(now);
    sqlx::query("UPDATE support_tickets SET document=?1,updated_us=?2,admin_activity_us=CASE WHEN ?3 THEN ?2 ELSE admin_activity_us END,user_activity_us=CASE WHEN ?3 THEN user_activity_us ELSE ?2 END WHERE id=?4")
        .bind(ticket.to_string()).bind(now.timestamp_micros()).bind(admin).bind(id).execute(db).await?;
    Ok(())
}

pub(super) async fn user_action(
    State(store): State<Store>,
    h: HeaderMap,
    Path(raw): Path<String>,
    action: Action,
) -> Result<Response> {
    let id = raw.trim();
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let who = reader(&store, &mut tx, &h, false).await?;
    let mut ticket = load(&mut tx, id, &who, false).await?;
    let now = DateTime::<Utc>::from(std::time::SystemTime::now());
    let (status, event, code, reason) = match action {
        Action::Cancel => (
            "CANCELLED",
            "TICKET_CANCELLED",
            "SUPPORT_TICKET_STATE_CONFLICT",
            "only untouched pending tickets can be cancelled",
        ),
        Action::Close => (
            "CLOSED",
            "TICKET_CLOSED",
            "SUPPORT_TICKET_STATE_CONFLICT",
            "ticket cannot be closed",
        ),
        Action::Reopen => (
            "PENDING_ADMIN",
            "TICKET_REOPENED",
            "SUPPORT_TICKET_REOPEN_EXPIRED",
            "ticket can only be reopened once within 7 days",
        ),
    };
    if !action.allowed(&ticket, now) {
        return Err(Error::OrderCreate(StatusCode::CONFLICT, code, reason));
    }
    match action {
        Action::Reopen => {
            ticket["reopen_count"] = 1.into();
            ticket
                .as_object_mut()
                .ok_or(Error::Data)?
                .remove("resolved_at");
        }
        _ => ticket["closed_at"] = json!(now),
    }
    ticket["status"] = status.into();
    save_activity(&mut tx, id, &mut ticket, false, now).await?;
    append_message(
        &mut tx,
        id,
        json!({"author_role":"SYSTEM","kind":"SYSTEM","event_type":event}),
        now,
    )
    .await?;
    let detail = render(&store, &mut tx, ticket, false).await?;
    tx.commit().await?;
    Ok(success(detail))
}
