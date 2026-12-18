use super::{Error, Result, capacity, usage::Record};
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::HashSet;

pub(super) struct Group {
    pub id: String,
    pub platform: String,
    pub admin: String,
    pub config: Value,
}

// Returns only a scheduling override. Billing and quotas belong to the original key.
pub(super) async fn account_group(
    db: &mut SqliteConnection,
    source: &str,
    config: &Value,
    cli: bool,
    paid: bool,
) -> Result<Option<Group>> {
    let restricted = |cfg: &Value| -> Result<bool> {
        cfg.get("claude_code_only")
            .map_or(Ok(false), |v| v.as_bool().ok_or_else(Error::storage))
    };
    if !restricted(config)? || cli {
        return Ok(None);
    }
    let mut visited = HashSet::from([source.to_owned()]);
    let mut target = config
        .get("fallback_group_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    while let Some(id) = target {
        if !visited.insert(id.clone()) {
            return Err(capacity());
        }
        let (raw, admin, platform): (String, String, String) = sqlx::query_as(
            "SELECT config,admin_config,platform FROM managed_groups WHERE id=? AND status='active' AND deleted_at IS NULL"
        ).bind(&id).fetch_optional(&mut *db).await?.ok_or_else(capacity)?;
        let cfg: Value = serde_json::from_str(&raw)?;
        if restricted(&cfg)? {
            target = cfg
                .get("fallback_group_id")
                .and_then(Value::as_str)
                .map(str::to_owned);
            continue;
        }
        if !Record::supports_messages_policy(&admin, paid)? {
            return Err(capacity());
        }
        return Ok(Some(Group {
            id,
            platform,
            admin,
            config: cfg,
        }));
    }
    Err(capacity())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sqlx::Connection;

    #[tokio::test]
    async fn cli_stays_in_source_and_other_clients_follow_only_configured_groups() {
        let mut db = sqlx::SqliteConnection::connect(":memory:").await.unwrap();
        sqlx::query("CREATE TABLE groups(id TEXT, platform TEXT, status TEXT, config TEXT, admin_config TEXT, deleted_at INTEGER)").execute(&mut db).await.unwrap();
        sqlx::query("CREATE VIEW managed_groups AS SELECT * FROM groups")
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::raw_sql(include_str!(
            "../../../../migrations/0461_openai_groups.sql"
        ))
        .execute(&mut db)
        .await
        .unwrap();
        let source = json!({"claude_code_only":true,"fallback_group_id":"target"});
        let admin = json!({"profit_control_enabled":false,"model_routing_enabled":false,"force_openai_fast":false,"force_openai_ultrafast":false,"free_openai_fast":false});
        sqlx::query("INSERT INTO groups VALUES ('target','anthropic','active','{}',?,NULL)")
            .bind(admin.to_string())
            .execute(&mut db)
            .await
            .unwrap();
        assert!(
            account_group(&mut db, "source", &source, false, true)
                .await
                .is_err()
        );
        sqlx::query("UPDATE groups SET platform='openai' WHERE id='target'")
            .execute(&mut db)
            .await
            .unwrap();
        assert!(matches!(
            account_group(&mut db, "source", &source, true, true).await,
            Ok(None)
        ));
        assert!(
            matches!(account_group(&mut db, "source", &source, false, true).await, Ok(Some(group)) if group.id == "target" && group.platform == "openai")
        );
        sqlx::query("UPDATE groups SET admin_config=json_set(admin_config,'$.profit_control_enabled',json('true'))")
            .execute(&mut db).await.unwrap();
        assert!(
            matches!(account_group(&mut db, "source", &source, false, false).await, Ok(Some(group)) if group.id == "target")
        );
        sqlx::query("UPDATE groups SET config=?")
            .bind(json!({"claude_code_only":true,"fallback_group_id":"source"}).to_string())
            .execute(&mut db)
            .await
            .unwrap();
        assert!(
            account_group(&mut db, "source", &source, false, false)
                .await
                .is_err()
        );
        assert!(
            account_group(
                &mut db,
                "source",
                &json!({"claude_code_only":true}),
                false,
                true
            )
            .await
            .is_err()
        );
    }
}
