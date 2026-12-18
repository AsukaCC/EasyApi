use super::*;
use crate::auth::scoped::{AdminCredential, ScopedPermission};
use crate::subscription_defaults::{Assignment, assign_term, blocker};
use axum::body::Bytes;
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};
use uuid::Uuid;
pub(super) mod bulk;

#[derive(Default)]
struct Request {
    user_id: String,
    group_id: String,
    validity_days: i64,
    notes: String,
}

#[derive(Default)]
struct Input<const BULK: bool> {
    grant: Request,
    ids: Vec<String>,
}

// Match encoding/json's case-insensitive names, last non-null scalar and ignored extras.
impl<'de, const BULK: bool> Deserialize<'de> for Input<BULK> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Fields<const B: bool>;
        impl<'de, const B: bool> Visitor<'de> for Fields<B> {
            type Value = Input<B>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a subscription assignment object")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut m: M,
            ) -> std::result::Result<Input<B>, M::Error> {
                let mut input = Input::<B>::default();
                let r = &mut input.grant;
                while let Some(k) = m.next_key::<String>()? {
                    match k.to_ascii_lowercase().as_str() {
                        "user_ids" if B => {
                            input.ids = m.next_value::<Option<Vec<String>>>()?.unwrap_or_default();
                        }
                        "user_id" if !B => {
                            if let Some(v) = m.next_value()? {
                                r.user_id = v
                            }
                        }
                        "group_id" => {
                            if let Some(v) = m.next_value()? {
                                r.group_id = v
                            }
                        }
                        "notes" => {
                            if let Some(v) = m.next_value()? {
                                r.notes = v
                            }
                        }
                        "validity_days" => {
                            if let Some(v) = m.next_value()? {
                                r.validity_days = v
                            }
                        }
                        _ => {
                            m.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(input)
            }
        }
        d.deserialize_map(Fields::<BULK>)
    }
}

impl<const BULK: bool> Input<BULK> {
    fn parse(body: &[u8]) -> Result<Self> {
        let mut input = serde_json::from_slice::<Option<Self>>(body)
            .map_err(|_| Error::BadRequest("Invalid request: invalid subscription assignment"))?
            .unwrap_or_default();
        let req = &mut input.grant;
        if BULK && (!(1..=100).contains(&input.ids.len()) || input.ids.iter().any(String::is_empty))
        {
            return Err(Error::BadRequest(
                "Invalid request: user_ids must contain 1 to 100 nonempty IDs",
            ));
        }
        if (!BULK && req.user_id.is_empty()) || req.group_id.is_empty() || req.validity_days > 36500
        {
            return Err(Error::BadRequest(if BULK {
                "Invalid request: group_id is required and validity_days must not exceed 36500"
            } else {
                "Invalid request: user_id and group_id are required and validity_days must not exceed 36500"
            }));
        }
        req.group_id = canonical(req.group_id.as_str());
        if req.validity_days <= 0 {
            req.validity_days = 30;
        }
        Ok(input)
    }
}

fn canonical(id: &str) -> String {
    Uuid::parse_str(id)
        .map(|id| id.to_string())
        .unwrap_or_else(|_| id.to_owned())
}

enum Source {
    Single,
    Bulk,
}
enum Grant {
    Direct(Value),
    Pending(Value),
}

async fn authorize(
    db: &mut SqliteConnection,
    credential: &AdminCredential,
) -> Result<admin::MutationAccess> {
    let access =
        admin::authorize_mutation(db, credential, ScopedPermission::SubscriptionAssign).await?;
    repo::policy(db, true, true).await?;
    Ok(access)
}

pub(super) async fn handler(
    State((store, zone)): State<(Store, Tz)>,
    credential: AdminCredential,
    body: Bytes,
) -> Result<Json<Value>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let access = authorize(&mut tx, &credential).await?;
    let mut input = Input::<false>::parse(&body)?.grant;
    input.user_id = canonical(&input.user_id);
    let data = match grant(&mut tx, &access, &input, zone, Source::Single).await? {
        Grant::Direct(row) => {
            let row = if access.key_scope.is_some() {
                row
            } else {
                receipt(&row)
            };
            json!({"activation_status":"active","subscription":row})
        }
        Grant::Pending(row) => {
            let row = if access.key_scope.is_none() {
                row
            } else if matches!(access.projection, admin::Projection::IdReceipt) {
                json!({"id":row["id"]})
            } else {
                let mut pending = json!({});
                for key in [
                    "id",
                    "user_id",
                    "group_id",
                    "platform",
                    "status",
                    "validity_days",
                    "expected_activation_at",
                ] {
                    pending[key] = row[key].clone();
                }
                pending
            };
            json!({"activation_status":"pending","pending_subscription":row})
        }
    };
    tx.commit().await?;
    Ok(ok(data))
}

async fn grant(
    db: &mut SqliteConnection,
    access: &admin::MutationAccess,
    input: &Request,
    zone: Tz,
    source: Source,
) -> Result<Grant> {
    let actor = access.actor.as_str();
    if input.user_id.trim().is_empty() || input.group_id.trim().is_empty() {
        return Err(Error::Rejected(
            StatusCode::BAD_REQUEST,
            "INVALID_INPUT",
            "user and group are required",
        ));
    }
    let group: Option<(String, String, String)> = sqlx::query_as(
        "SELECT subscription_type,status,platform FROM managed_groups WHERE id=? AND deleted_at IS NULL",
    )
    .bind(&input.group_id)
    .fetch_optional(&mut *db)
    .await?;
    let (kind, status, platform) = group.ok_or(Error::Rejected(
        StatusCode::NOT_FOUND,
        "GROUP_NOT_FOUND",
        "group not found",
    ))?;
    if kind != "subscription" {
        return Err(Error::Rejected(
            StatusCode::BAD_REQUEST,
            "GROUP_NOT_SUBSCRIPTION_TYPE",
            "group is not a subscription type",
        ));
    }
    if status != "active" {
        return Err(Error::Rejected(
            StatusCode::CONFLICT,
            "SUBSCRIPTION_GROUP_INACTIVE",
            "subscription group is inactive",
        ));
    }
    let platform = platform.trim().to_lowercase();
    if platform.is_empty() {
        return Err(Error::Rejected(
            StatusCode::BAD_REQUEST,
            "SUBSCRIPTION_PLATFORM_REQUIRED",
            "subscription group platform is required",
        ));
    }
    if !sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL)",
    )
    .bind(&input.user_id)
    .fetch_one(&mut *db)
    .await?
    {
        return Err(Error::Internal);
    }
    let now = DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    if let Some((block, expected)) = blocker(db, &input.user_id, &platform, now).await? {
        let source = match source {
            Source::Single => "admin_assignment",
            Source::Bulk => "admin_bulk_assignment",
        };
        let row=sqlx::query("INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,status,assigned_by,notes,created_at_us,updated_at_us,blocked_by,expected_activation_us) VALUES(?1,?2,?3,?4,?5,?6,'PENDING',?7,?8,?9,?9,?10,?11) ON CONFLICT(user_id,platform) WHERE status='PENDING' DO NOTHING RETURNING *,NULL AS group_name")
            .bind(Uuid::now_v7().to_string()).bind(&input.user_id).bind(&input.group_id).bind(&platform).bind(input.validity_days).bind(source).bind(actor).bind(&input.notes).bind(now).bind(block).bind(expected).fetch_optional(&mut *db).await?
            .ok_or(Error::Rejected(StatusCode::CONFLICT,"SUBSCRIPTION_PLATFORM_PENDING_EXISTS","a pending subscription already exists for this platform"))?;
        return Ok(Grant::Pending(pending::dto(&row)?));
    }
    let id = assign_term(
        db,
        Assignment {
            owner: &input.user_id,
            gid: &input.group_id,
            days: input.validity_days,
            notes: &input.notes,
            assigned_by: Some(actor),
        },
        now,
        zone,
    )
    .await?;
    let row = admin::read_detail(db, &id, zone, access.projection).await?;
    Ok(Grant::Direct(row))
}

fn fields(row: &Value, keys: &[(&str, &str)]) -> Value {
    if row.is_null() {
        return Value::Null;
    }
    Value::Object(
        keys.iter()
            .map(|&(name, k)| (name.into(), row[k].clone()))
            .collect(),
    )
}

fn receipt(row: &Value) -> Value {
    // The grant returns Go service field names rather than the admin list DTO.
    // Never expose the original service's auth material via either joined user.
    let mut data = fields(
        row,
        &[
            ("ID", "id"),
            ("UserID", "user_id"),
            ("GroupID", "group_id"),
            ("StartsAt", "starts_at"),
            ("ExpiresAt", "expires_at"),
            ("Status", "status"),
            ("DailyWindowStart", "daily_window_start"),
            ("WeeklyWindowStart", "weekly_window_start"),
            ("MonthlyWindowStart", "monthly_window_start"),
            ("DailyUsageUSD", "daily_usage_usd"),
            ("WeeklyUsageUSD", "weekly_usage_usd"),
            ("MonthlyUsageUSD", "monthly_usage_usd"),
            ("AssignedBy", "assigned_by"),
            ("AssignedAt", "assigned_at"),
            ("Notes", "notes"),
            ("CreatedAt", "created_at"),
            ("UpdatedAt", "updated_at"),
            ("DeletedAt", "revoked_at"),
            ("ResetCards", "reset_cards"),
        ],
    );
    let person = &[
        ("ID", "id"),
        ("Email", "email"),
        ("Username", "username"),
        ("Role", "role"),
        ("Status", "status"),
    ];
    data["User"] = fields(&row["user"], person);
    data["AssignedByUser"] = fields(&row["assigned_by_user"], person);
    data["Group"] = fields(
        &row["group"],
        &[
            ("ID", "id"),
            ("Name", "name"),
            ("Platform", "platform"),
            ("SubscriptionType", "subscription_type"),
            ("Status", "status"),
            ("RateMultiplier", "rate_multiplier"),
        ],
    );
    data["ResetCards"]["expiry_breakdown"] = Value::Null;
    data
}
