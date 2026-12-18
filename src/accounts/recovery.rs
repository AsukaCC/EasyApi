use super::{Error, Result, crypto, list, record_change, weekly};
use crate::{Store, auth::Subject, proxies};
use serde::Deserializer;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde_json::{Value, json};
use sqlx::SqliteConnection;

// Go stores either a free-form reason or a JSON TempUnschedState. Keep the
// fixed fields even at zero and omit only the optional zero-valued fields.
fn temp_state(reason: &str, deadline: i64, now: i64) -> Value {
    let mut state = json!({"until_unix":0,"triggered_at_unix":0,"status_code":0,
        "matched_keyword":"","rule_index":0,"error_message":""});
    if !reason.is_empty() {
        struct Fields<'a>(&'a mut Value);
        impl<'de> Visitor<'de> for Fields<'_> {
            type Value = ();
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("temporary account status")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<(), M::Error> {
                while let Some(field) = map.next_key::<String>()? {
                    let key = field.to_ascii_lowercase();
                    match key.as_str() {
                        "until_unix"
                        | "triggered_at_unix"
                        | "status_code"
                        | "rule_index"
                        | "trigger_count"
                        | "trigger_threshold"
                        | "trigger_window_minutes" => {
                            if let Some(n) = map.next_value::<Option<i64>>()? {
                                self.0[&key] = n.into();
                            }
                        }
                        "matched_keyword" | "error_message" | "scope" | "model" => {
                            if let Some(s) = map.next_value::<Option<String>>()? {
                                self.0[&key] = s.into();
                            }
                        }
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(())
            }
        }
        let mut parsed = state.clone();
        let mut input = serde_json::Deserializer::from_str(reason);
        if reason.trim() == "null"
            || (input.deserialize_map(Fields(&mut parsed)).is_ok() && input.end().is_ok())
        {
            state = parsed;
        } else {
            state["error_message"] = reason.into();
        }
    }
    if state["until_unix"] == 0 {
        state["until_unix"] = deadline.into();
    }
    if state["until_unix"].as_i64().is_none_or(|t| t <= now) {
        return json!({"active":false});
    }
    for k in [
        "trigger_count",
        "trigger_threshold",
        "trigger_window_minutes",
        "scope",
        "model",
    ] {
        if state[k] == 0 || state[k] == "" {
            state.as_object_mut().expect("state object").remove(k);
        }
    }
    json!({"active":true,"state":state})
}

#[derive(sqlx::FromRow)]
struct Runtime {
    envelope: Option<Vec<u8>>,
    status: String,
    until: Option<i64>,
    has_rate_limit: bool,
    now: i64,
}

async fn load(db: &mut SqliteConnection, id: &str) -> Result<Option<Runtime>> {
    Ok(sqlx::query_as("SELECT d.envelope,coalesce(d.status,'') status,d.temp_unschedulable_until AS until,
        (d.rate_limited_at IS NOT NULL OR d.rate_limit_reset_at IS NOT NULL OR d.overload_until IS NOT NULL OR d.fable_limit_until IS NOT NULL) has_rate_limit, unixepoch() AS now
        FROM managed_upstream_accounts a LEFT JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL")
        .bind(id).fetch_optional(db).await?)
}

pub(super) async fn status(store: &Store, who: &Subject, id: &str) -> Result<Value> {
    let mut tx = store.0.begin().await?;
    proxies::admin(&mut tx, who).await?;
    let row = load(&mut tx, id).await?.ok_or(Error::AccountNotFound)?;
    let envelope = row.envelope.ok_or(Error::Storage)?;
    tx.commit().await?;
    let Some(until) = row.until.filter(|&t| t > row.now) else {
        return Ok(json!({"active":false}));
    };
    let fields = crypto::open(&store.1, id, &envelope)?;
    Ok(temp_state(
        &fields.temp_unschedulable_reason,
        until,
        row.now,
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Recover,
    ClearTemp,
    ClearRateLimit,
    ClearError,
}

pub(super) async fn apply(store: &Store, who: &Subject, id: &str, action: Action) -> Result<Value> {
    let mut tx = change(store, who, id, action).await?;
    let response = if action == Action::ClearTemp {
        json!({"message":"Temp unschedulable cleared successfully"})
    } else {
        list::detail(&mut tx, store, id).await?
    };
    tx.commit().await?;
    Ok(response)
}

pub(crate) async fn recover_after_usage(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    envelope: &[u8],
) -> Result<()> {
    let mut fields = crypto::open(&store.1, id, envelope)?;
    let message = fields.error_message.to_ascii_lowercase();
    if ![
        "token refresh failed",
        "invalid_client",
        "missing_project_id",
        "unauthenticated",
    ]
    .iter()
    .any(|needle| message.contains(needle))
    {
        return Ok(());
    }
    fields.error_message.clear();
    let sealed = crypto::seal(&store.1, id, &fields)?;
    let mut change = sqlx::Connection::begin(db).await?;
    let updated:Option<String> = sqlx::query_scalar(
        "UPDATE upstream_account_data SET status='active',envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE account_id=? AND status='error' AND envelope=?
         AND EXISTS (SELECT 1 FROM managed_upstream_accounts a WHERE a.id=account_id AND a.deleted_at IS NULL)
         RETURNING updated_at")
        .bind(sealed).bind(id).bind(envelope).fetch_optional(&mut *change).await?;
    if let Some(updated) = updated {
        weekly::save(&mut change, id, fields.extra.as_ref(), &updated).await?;
        record_change(&mut change, id).await?;
    }
    change.commit().await?;
    Ok(())
}

// Keep each account change atomic with its notification. The single-account
// response reads the updated details before commit; a batch needs only the count.
async fn change(
    store: &Store,
    who: &Subject,
    id: &str,
    action: Action,
) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    proxies::authorize_write(&mut tx, who).await?;
    change_on(&mut tx, store, id, action).await?;
    Ok(tx)
}

pub(super) async fn change_on(
    db: &mut SqliteConnection,
    store: &Store,
    id: &str,
    action: Action,
) -> Result<()> {
    let Some(row) = load(db, id).await? else {
        if action != Action::ClearTemp {
            return Err(Error::AccountNotFound);
        }
        // The pinned DELETE acknowledges an absent account and releases its scheduler block.
        record_change(db, id).await?;
        return Ok(());
    };
    let envelope = row.envelope.ok_or(Error::Storage)?;
    let mut fields = crypto::open(&store.1, id, &envelope)?;
    let model_limits = fields
        .extra
        .as_ref()
        .and_then(|m| m.get("model_rate_limits"));
    let has_models = match model_limits {
        None | Some(Value::Null) => false,
        Some(Value::Object(m)) => !m.is_empty(),
        Some(_) => true,
    };
    let clear_error =
        action == Action::ClearError || (action == Action::Recover && row.status == "error");
    let clear_temp =
        action != Action::Recover || row.has_rate_limit || row.until.is_some() || has_models;
    let clear_global = clear_temp && action != Action::ClearTemp;
    if clear_error || clear_temp {
        if clear_error || clear_global {
            sqlx::query("DELETE FROM openai_forbidden_counts WHERE account_id=?")
                .bind(id)
                .execute(&mut *db)
                .await?;
        }
        let mut private_changed = false;
        if clear_error && !fields.error_message.is_empty() {
            fields.error_message.clear();
            private_changed = true;
        }
        if clear_temp {
            private_changed |= !fields.temp_unschedulable_reason.is_empty();
            fields.temp_unschedulable_reason.clear();
            if let Some(extra) = fields.extra.as_mut() {
                private_changed |= extra.remove("model_rate_limits").is_some();
            }
        }
        let sealed = if private_changed {
            Some(crypto::seal(&store.1, id, &fields)?)
        } else {
            None
        };
        let updated:String=sqlx::query_scalar(
            "UPDATE upstream_account_data SET envelope=coalesce(?1,envelope),
             status=CASE WHEN ?2 THEN 'active' ELSE status END,
             rate_limited_at=CASE WHEN NOT ?3 THEN rate_limited_at END,
             rate_limit_reset_at=CASE WHEN NOT ?3 THEN rate_limit_reset_at END,
             overload_until=CASE WHEN NOT ?3 THEN overload_until END,
             temp_unschedulable_until=CASE WHEN NOT ?4 THEN temp_unschedulable_until END,
             fable_limit_until=CASE WHEN NOT ?4 THEN fable_limit_until END,
             updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?5 RETURNING updated_at"
        ).bind(sealed).bind(clear_error).bind(clear_global).bind(clear_temp).bind(id).fetch_one(&mut *db).await?;
        weekly::save(db, id, fields.extra.as_ref(), &updated).await?;
        record_change(db, id).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn usage_recovery_preserves_limits_and_skips_a_replaced_envelope() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(&directory.path().join("db")).await.unwrap();
        let id = uuid::Uuid::now_v7().to_string();
        let mut tx = store.0.begin().await.unwrap();
        sqlx::query("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,'quota','openai','oauth')")
            .bind(&id).execute(&mut *tx).await.unwrap();
        let mut fields = crate::accounts::dto::PrivateFields {
            error_message: "OAuth TOKEN REFRESH FAILED".into(),
            temp_unschedulable_reason: "busy".into(),
            credentials: Default::default(),
            extra: None,
            notes: None,
        };
        let sealed = crypto::seal(&store.1, &id, &fields).ok().unwrap();
        sqlx::query("INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause,status,rate_limit_reset_at) VALUES(?,?,randomblob(32),'b',0,1,1,10000,1,'error',99)")
            .bind(&id).bind(&sealed).execute(&mut *tx).await.unwrap();
        fields.error_message = "unrelated".into();
        let changed = crypto::seal(&store.1, &id, &fields).ok().unwrap();
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(&changed)
            .bind(&id)
            .execute(&mut *tx)
            .await
            .unwrap();
        recover_after_usage(&mut tx, &store, &id, &sealed)
            .await
            .ok()
            .unwrap();
        recover_after_usage(&mut tx, &store, &id, &changed)
            .await
            .ok()
            .unwrap();
        let status: String =
            sqlx::query_scalar("SELECT status FROM upstream_account_data WHERE account_id=?")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(status, "error");
        sqlx::query("UPDATE upstream_account_data SET envelope=? WHERE account_id=?")
            .bind(&sealed)
            .bind(&id)
            .execute(&mut *tx)
            .await
            .unwrap();
        recover_after_usage(&mut tx, &store, &id, &sealed)
            .await
            .ok()
            .unwrap();
        let (status,limit,envelope):(String,i64,Vec<u8>) = sqlx::query_as("SELECT status,rate_limit_reset_at,envelope FROM upstream_account_data WHERE account_id=?").bind(&id).fetch_one(&mut *tx).await.unwrap();
        assert_eq!((status.as_str(), limit), ("active", 99));
        let result = crypto::open(&store.1, &id, &envelope).ok().unwrap();
        assert!(result.error_message.is_empty());
        assert_eq!(result.temp_unschedulable_reason, "busy");
    }
    #[test]
    fn original_reason_formats_and_embedded_deadline() {
        for input in ["", "null", "{}"] {
            let s = temp_state(input, 900, 600);
            assert_eq!(
                s["state"],
                json!({"until_unix":900,"triggered_at_unix":0,"status_code":0,"matched_keyword":"","rule_index":0,"error_message":""})
            );
        }
        for input in [
            "fixture reason",
            r#"{"rule_index":"bad","status_code":5}"#,
            "{} trailing",
            "[]",
        ] {
            assert_eq!(temp_state(input, 900, 600)["state"]["error_message"], input);
        }
        let s = temp_state(
            r#"{"UNTIL_UNIX":1000,"status_code":429,"Status_Code":null,"rule_index":2,"trigger_count":3,"trigger_threshold":3,"trigger_window_minutes":10,"scope":"account","model":"","private":true}"#,
            900,
            600,
        );
        assert_eq!(
            s["state"],
            json!({"until_unix":1000,"status_code":429,"rule_index":2,"trigger_count":3,"trigger_threshold":3,"trigger_window_minutes":10,"scope":"account","error_message":"","matched_keyword":"","triggered_at_unix":0})
        );
        assert_eq!(
            temp_state(r#"{"until_unix":600}"#, 900, 600),
            json!({"active":false})
        );
    }
}
