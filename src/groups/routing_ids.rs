use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::{BTreeSet, HashMap};

/// Resolve references in the read projection. The source snapshot is used for reconciliation.
pub(crate) async fn resolve(
    db: &mut SqliteConnection,
    groups: &mut [Value],
) -> Result<(), sqlx::Error> {
    let mut references = BTreeSet::new();
    for group in groups.iter() {
        let Some(id) = group["id"].as_str() else {
            continue;
        };
        let routes = group["model_routing"]
            .as_object()
            .into_iter()
            .flat_map(|rules| rules.values());
        let manifest = group.pointer("/codex_models_manifest_config/account_ids");
        for ids in routes.chain(manifest).filter_map(Value::as_array) {
            references.extend(
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(|account| (id, account)),
            );
        }
    }
    if references.is_empty() {
        return Ok(());
    }
    let rows: Vec<(String,String,String)> = sqlx::query_as(
        "SELECT b.group_id, o.source_account_id, o.account_id FROM json_each(?) ref
         JOIN legacy_account_profit_manifest m ON m.singleton=1
         JOIN account_import_origins o ON o.source_id=m.source_id AND o.source_account_id=ref.value->>1
         JOIN upstream_accounts a ON a.id=o.account_id AND a.deleted_at IS NULL
         JOIN upstream_account_groups b ON b.account_id=a.id AND b.group_id=ref.value->>0
         WHERE NOT EXISTS (SELECT 1 FROM upstream_accounts local WHERE local.id=o.source_account_id)"
    ).bind(serde_json::json!(references).to_string()).fetch_all(db).await?;
    let mut bindings = HashMap::<String, HashMap<String, String>>::new();
    for (group, source, local) in rows {
        bindings.entry(group).or_default().insert(source, local);
    }
    for group in groups {
        let Some(accounts) = group["id"].as_str().and_then(|id| bindings.get(id)) else {
            continue;
        };
        let replace = |ids: &mut Vec<Value>| {
            for id in ids {
                if let Some(local) = id.as_str().and_then(|source| accounts.get(source)) {
                    *id = Value::String(local.clone());
                }
            }
        };
        if let Some(rules) = group
            .get_mut("model_routing")
            .and_then(Value::as_object_mut)
        {
            rules
                .values_mut()
                .filter_map(Value::as_array_mut)
                .for_each(replace);
        }
        if let Some(ids) = group
            .pointer_mut("/codex_models_manifest_config/account_ids")
            .and_then(Value::as_array_mut)
        {
            replace(ids);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sqlx::Connection;

    #[tokio::test]
    async fn resolves_only_verified_live_members_and_preserves_stored_order() {
        let mut db = SqliteConnection::connect(":memory:").await.unwrap();
        sqlx::raw_sql("
            CREATE TABLE account_import_origins(source_id TEXT,source_account_id TEXT,account_id TEXT);
            CREATE TABLE legacy_account_profit_manifest(singleton INTEGER,source_id TEXT);
            CREATE TABLE upstream_accounts(id TEXT,deleted_at INTEGER);
            CREATE TABLE upstream_account_groups(account_id TEXT,group_id TEXT);
            INSERT INTO legacy_account_profit_manifest VALUES(1,'source');
            INSERT INTO upstream_accounts VALUES('new',NULL),('ordinary',NULL),('removed',NULL),('deleted',1);
            INSERT INTO upstream_account_groups VALUES('new','group'),('ordinary','group'),('deleted','group');
            INSERT INTO account_import_origins VALUES('source','old','new'),('source','gone','removed'),
                ('other','wrong','ordinary'),('source','archived','deleted');
        ").execute(&mut db).await.unwrap();
        let mut groups = [
            json!({"id":"group","model_routing":{"a":["wrong","old","gone","archived","new"],"b":[]}}),
            json!({"id":"elsewhere","model_routing":{"a":["old"]}}),
            json!({"id":"group","codex_models_manifest_config":{"enabled":true,"fallback_to_scheduler":true,"account_ids":["ordinary","old","gone","wrong"]}}),
            json!({"id":"group","model_routing":{"a":["old"]},"codex_models_manifest_config":{"enabled":false,"account_ids":["old"]}}),
        ];
        resolve(&mut db, &mut groups).await.unwrap();
        assert_eq!(
            groups[0]["model_routing"],
            json!({"a":["wrong","new","gone","archived","new"],"b":[]})
        );
        assert_eq!(groups[1]["model_routing"]["a"], json!(["old"]));
        assert_eq!(
            groups[2],
            json!({"id":"group","codex_models_manifest_config":{"enabled":true,"fallback_to_scheduler":true,"account_ids":["ordinary","new","gone","wrong"]}})
        );
        assert_eq!(groups[3]["model_routing"]["a"], json!(["new"]));
        assert_eq!(
            groups[3]["codex_models_manifest_config"],
            json!({"enabled":false,"account_ids":["new"]})
        );
    }
}
