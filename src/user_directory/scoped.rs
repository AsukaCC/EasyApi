use crate::auth::{
    Error,
    scoped::{AdminCredential, ScopedPermission},
};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

pub(super) struct UserFields {
    balances: bool,
    groups: bool,
}

impl UserFields {
    pub(super) async fn authorized(
        db: &mut SqliteConnection,
        credential: &AdminCredential,
        archived: bool,
    ) -> Result<Option<Self>, Error> {
        let AdminCredential::Key(key) = credential else {
            credential.actor_on(db, ScopedPermission::UsersRead).await?;
            return Ok(None);
        };
        let (_, policy) = key.verified_policy(db).await?;
        let permission = if archived {
            ScopedPermission::FullAccess
        } else {
            ScopedPermission::UsersRead
        };
        let reader = permission.authorize_policy(&policy)?;
        let allowed = |name| {
            policy
                .global_permissions
                .iter()
                .flatten()
                .any(|p| p == name)
        };
        Ok(reader.restricted.then(|| Self {
            balances: allowed("users.balance.read"),
            groups: allowed("groups.read"),
        }))
    }

    pub(super) fn project(&self, user: &Value, enriched_detail: bool) -> Value {
        let mut out = json!({});
        for key in [
            "id",
            "email",
            "username",
            "role",
            "status",
            "concurrency",
            "rpm_limit",
            "last_active_at",
            "created_at",
            "updated_at",
            "deleted_at",
        ] {
            out[key] = user[key].clone();
        }
        if self.balances {
            out["balance"] = user["available_balance"].clone();
            out["frozen_balance"] = if enriched_detail {
                user["frozen_recharge_balance"].clone()
            } else {
                json!(0)
            };
            out["total_recharged"] = user["total_recharged"].clone();
        }
        if self.groups {
            out["allowed_groups"] = user["allowed_groups"].clone();
            out["group_rates"] = match user.get("group_rates") {
                Some(rates) => rates.clone(),
                None if enriched_detail => json!({}),
                None => Value::Null,
            };
        }
        out
    }
}
