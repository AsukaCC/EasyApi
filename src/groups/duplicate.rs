mod legacy;
use super::reasoning;
use super::{Error, Result, admin, locale};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection};
use std::collections::BTreeMap;

type Reply = (Value, Option<&'static str>);
// Outer failures abort the transaction. Inner failures can commit only a short retry-backoff receipt.
pub(super) async fn execute(
    db: &mut SqliteConnection,
    store: &crate::Store,
    source: &str,
    actor: &str,
    key: &str,
) -> Result<Result<Reply>> {
    if key.is_empty() {
        return Ok(Ok((clone_group(db, source, None).await?, None)));
    }
    // Older interactive-admin receipts use the bare key digest. Machine keys
    // get an independent namespace for each key and policy revision.
    let digest = if actor.starts_with("admin-key:") {
        Sha256::digest(format!("admin.groups.duplicate\0{actor}\0{key}").as_bytes())
    } else {
        Sha256::digest(key.as_bytes())
    };
    let operation = hex::encode(Sha256::digest(format!(
        "admin.groups.duplicate\0{actor}\0{source}\0{key}"
    )));
    let prior: Option<String> = sqlx::query_scalar(
        "SELECT id FROM managed_groups WHERE duplicate_operation_id=? AND deleted_at IS NULL",
    )
    .bind(&operation)
    .fetch_optional(&mut *db)
    .await?;
    let now: i64 = sqlx::query_scalar("SELECT unixepoch()")
        .fetch_one(&mut *db)
        .await?;
    sqlx::query("DELETE FROM group_duplicate_receipts WHERE expires_at<=?")
        .bind(now)
        .execute(&mut *db)
        .await?;
    if let Some((old, response, retry_at)) = sqlx::query_as::<_, (String, Option<String>, i64)>(
        "SELECT operation_id,response,retry_at FROM group_duplicate_receipts WHERE key_digest=?",
    )
    .bind(&digest[..])
    .fetch_optional(&mut *db)
    .await?
    {
        if old != operation {
            return Err(Error::KeyConflict);
        }
        if let Some(response) = response {
            return Ok(Ok((
                serde_json::from_str(&response)?,
                Some("x-idempotency-replayed"),
            )));
        }
        if retry_at > now {
            return Err(Error::RetryBackoff);
        }
        // Large replies are recovered by UUID, not truncated and returned as invalid JSON.
        if retry_at == 0
            && let Some(id) = &prior
        {
            return Ok(Ok((
                admin::by_id(db, id).await?,
                Some("x-idempotency-recovered"),
            )));
        }
    }
    if let Some(reply) = legacy::replay(db, store, actor, source, key, prior.as_deref()).await? {
        return Ok(Ok(reply));
    }
    let mut save = db.begin().await?;
    let result = if let Some(id) = prior {
        admin::by_id(&mut save, &id).await
    } else {
        clone_group(&mut save, source, Some(&operation)).await
    };
    let (reply, response, retry) = match result {
        Ok(v) => {
            save.commit().await?;
            let response = cached_response(&v)?;
            (Ok((v, None)), response, 0)
        }
        Err(e) => {
            save.rollback().await?;
            (Err(e), None, now + 5)
        }
    };
    sqlx::query("INSERT INTO group_duplicate_receipts(key_digest,operation_id,response,retry_at,expires_at) VALUES(?,?,?,?,?) ON CONFLICT(key_digest) DO UPDATE SET response=excluded.response,retry_at=excluded.retry_at,expires_at=excluded.expires_at").bind(&digest[..]).bind(operation).bind(response).bind(retry).bind(now+86400).execute(db).await?;
    Ok(reply)
}

fn cached_response(value: &Value) -> Result<Option<String>> {
    // The upstream coordinator masks sensitive JSON object keys only in the stored replay.
    fn redact(v: &mut Value, depth: usize) {
        if depth > 32 {
            *v = json!("<depth limit exceeded>");
            return;
        }
        match v {
            Value::Object(fields) => {
                for (key, child) in fields {
                    match key.trim().to_ascii_lowercase().as_str() {
                        "authorization_code" | "code" | "code_verifier" | "access_token"
                        | "refresh_token" | "id_token" | "client_secret" | "password" => {
                            *child = json!("***");
                        }
                        _ => redact(child, depth + 1),
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| redact(item, depth + 1)),
            _ => {}
        }
    }
    let mut snapshot = value.clone();
    redact(&mut snapshot, 0);
    let encoded = serde_json::to_string(&snapshot)?;
    Ok((encoded.len() <= 64 * 1024).then_some(encoded))
}

fn copy_name(original: &str, n: u64) -> String {
    let suffix = if n == 1 {
        " (Copy)".into()
    } else {
        format!(" (Copy {n})")
    };
    original
        .trim()
        .chars()
        .take(100 - suffix.len())
        .collect::<String>()
        + &suffix
}

#[derive(sqlx::FromRow)]
struct Source {
    name: String,
    platform: String,
    i18n: String,
    config: String,
    admin_config: Option<String>,
    default_validity_days: Option<i64>,
}
async fn clone_group(
    db: &mut SqliteConnection,
    source: &str,
    operation: Option<&str>,
) -> Result<Value> {
    let src=sqlx::query_as::<_,Source>("SELECT name,platform,i18n,config,admin_config,default_validity_days FROM managed_groups WHERE id=? AND deleted_at IS NULL").bind(source).fetch_optional(&mut *db).await?.ok_or(Error::GroupNotFound)?;
    src.default_validity_days.ok_or(Error::Data)?; // v33 legacy candidates must be rebuilt from the staged source.
    let mut texts: BTreeMap<String, locale::Text> = serde_json::from_str(&src.i18n)?;
    texts.retain(|_, v| {
        v.name.clear();
        !v.description.is_empty()
    });
    let mut cfg: Value = serde_json::from_str(&src.config)?;
    let mut admin_cfg: Value =
        serde_json::from_str(src.admin_config.as_deref().ok_or(Error::Data)?)?;
    if !cfg.is_object() || !admin_cfg.is_object() {
        return Err(Error::Data);
    }
    // Fixed cloneGroupForDuplicate does not assign these two fields, even when configured on source.
    cfg["long_context_pricing_enabled"] = json!(false);
    admin_cfg["model_pricing"] = Value::Null;
    admin_cfg["codex_models_manifest_config"] = json!({"enabled":false});
    reasoning::sanitize(&src.platform, &mut cfg);
    let oauth = cfg
        .get("require_oauth_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let id = uuid::Uuid::now_v7().to_string();
    let mut n = 1;
    let name = loop {
        let name = copy_name(&src.name, n);
        // Ent's MaxLen(100) is a byte validator after the service truncates by Unicode scalars.
        if name.len() > 100 {
            return Err(Error::UpdateService);
        }
        if !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM managed_groups WHERE name=? AND deleted_at IS NULL)",
        )
        .bind(&name)
        .fetch_one(&mut *db)
        .await?
        {
            break name;
        }
        n += 1;
    };
    sqlx::query("INSERT INTO groups(id,name,description,platform,status,is_exclusive,subscription_type,sort_order,rate_units,i18n,config,admin_config,model_forwarding,default_validity_days,duplicate_operation_id) SELECT ?,?,description,platform,'inactive',is_exclusive,subscription_type,sort_order,rate_units,?,?,?,model_forwarding,default_validity_days,? FROM managed_groups WHERE id=?").bind(&id).bind(name).bind(serde_json::to_string(&texts)?).bind(cfg.to_string()).bind(admin_cfg.to_string()).bind(operation).bind(source).execute(&mut *db).await?;
    sqlx::query("INSERT INTO upstream_account_groups(account_id,group_id,priority) SELECT b.account_id,?,b.priority FROM upstream_account_groups b JOIN upstream_accounts a ON a.id=b.account_id WHERE b.group_id=? AND a.deleted_at IS NULL AND (NOT ? OR a.account_type<>'apikey')").bind(&id).bind(source).bind(oauth).execute(&mut *db).await.map_err(|_| Error::UpdateService)?;
    super::repo::record_change(db, &id)
        .await
        .map_err(|_| Error::UpdateService)?;
    admin::by_id(db, &id).await
}
