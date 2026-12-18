use super::{
    Error, Json, JsonRejection, Result, State, Store, Value, json, json_field, require_source,
    stamp, success,
};
use axum::{extract::Path, http::HeaderMap, response::Response};
use serde::Deserialize;
use sqlx::{Row, SqliteConnection};
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(in crate::user_directory) struct Update {
    // Go's JSON decoder treats a null string map value as an empty string.
    values: BTreeMap<String, Option<String>>,
}

pub(in crate::user_directory) async fn get(
    State(store): State<Store>,
    Path(id): Path<String>,
    credential: crate::auth::scoped::AdminCredential,
) -> Result<Response> {
    let mut tx = store.0.begin().await?;
    credential
        .actor_on(&mut tx, crate::auth::scoped::ScopedPermission::UsersRead)
        .await?;
    let id = crate::user_directory::user_id(&id)?;
    require_source(&mut tx).await?;
    let values = read(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(success(values))
}

pub(in crate::user_directory) async fn put(
    State(store): State<Store>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: std::result::Result<Json<Update>, JsonRejection>,
) -> Result<Response> {
    let claims = store.admin_claims(&headers)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &claims).await?;
    let id = crate::user_directory::user_id(&id)?;
    let updates = body.map_err(|_| Error::BadUpdate)?.0;
    require_source(&mut tx).await?;
    save(&mut tx, &id, updates).await?;
    let values = read(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(success(values))
}

async fn read(db: &mut SqliteConnection, owner: &str) -> Result<Value> {
    let rows=sqlx::query("SELECT id,attribute_id,value,created_us,updated_us FROM user_attribute_values WHERE user_id=? ORDER BY id").bind(owner).fetch_all(db).await?;
    let mut values = Vec::with_capacity(rows.len());
    for r in rows {
        values.push(json!({"id":r.try_get::<String,_>("id")?,"user_id":owner,"attribute_id":r.try_get::<String,_>("attribute_id")?,"value":r.try_get::<Option<String>,_>("value")?.unwrap_or_default(),"created_at":stamp(r.try_get("created_us")?)?,"updated_at":stamp(r.try_get("updated_us")?)?}));
    }
    Ok(json!(values))
}

async fn save(db: &mut SqliteConnection, owner: &str, updates: Update) -> Result<()> {
    if updates.values.is_empty() {
        return Ok(());
    }
    // Only submitted fields participate, including required ones. Omitted rows stay untouched.
    let rows=sqlx::query("SELECT id,name,type,required,options,validation FROM user_attribute_definitions WHERE deleted_us IS NULL AND enabled=1 AND id IN (SELECT value FROM json_each(?))")
        .bind(json!(updates.values.keys().collect::<Vec<_>>()).to_string()).fetch_all(&mut *db).await?;
    if rows.len() != updates.values.len() {
        return Err(Error::AttributeNotFound);
    }
    for r in rows {
        let value = updates.values[r.try_get::<&str, _>("id")?]
            .as_deref()
            .unwrap_or_default();
        validate(
            r.try_get("name")?,
            r.try_get("type")?,
            r.try_get("required")?,
            &json_field(r.try_get("options")?)?,
            &json_field(r.try_get("validation")?)?,
            value,
        )?;
    }
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    for (attribute, value) in updates.values {
        sqlx::query("INSERT INTO user_attribute_values(id,user_id,attribute_id,value,created_us,updated_us) VALUES(?,?,?,?,?,?) ON CONFLICT(user_id,attribute_id) DO UPDATE SET value=excluded.value,updated_us=excluded.updated_us")
            .bind(uuid::Uuid::now_v7().to_string()).bind(owner).bind(attribute).bind(value.unwrap_or_default()).bind(now).bind(now).execute(&mut *db).await.map_err(|_|Error::BatchWrite)?;
    }
    Ok(())
}

fn validate(
    name: &str,
    kind: &str,
    required: bool,
    options: &Value,
    rules: &Value,
    value: &str,
) -> Result<()> {
    let invalid = |suffix: &str| Error::AttributeInvalid(format!("{name} {suffix}"));
    if value.is_empty() {
        return if required {
            Err(invalid("is required"))
        } else {
            Ok(())
        };
    }
    // The Go service uses len(string), not rune count, and Atoi, not floating point.
    let length = value.len() as i64;
    if let Some(n) = rules["min_length"].as_i64()
        && length < n
    {
        return Err(invalid(&format!("must be at least {n} characters")));
    }
    if let Some(n) = rules["max_length"].as_i64()
        && length > n
    {
        return Err(invalid(&format!("must be at most {n} characters")));
    }
    if kind == "number" {
        let number = value
            .parse::<i64>()
            .map_err(|_| invalid("must be a number"))?;
        if let Some(n) = rules["min"].as_i64()
            && number < n
        {
            return Err(invalid(&format!("must be at least {n}")));
        }
        if let Some(n) = rules["max"].as_i64()
            && number > n
        {
            return Err(invalid(&format!("must be at most {n}")));
        }
    }
    if let Some(p) = rules["pattern"].as_str().filter(|p| !p.is_empty()) {
        let regex = super::pattern::compile(p).ok_or_else(|| invalid("has an invalid pattern"))?;
        if !regex.is_match(value) {
            return Err(rules["message"]
                .as_str()
                .filter(|m| !m.is_empty())
                .map(|s| Error::AttributeInvalid(s.into()))
                .unwrap_or_else(|| invalid("format is invalid")));
        }
    }
    let allowed = |v: &str| {
        options
            .as_array()
            .is_some_and(|o| o.iter().any(|i| i["value"].as_str() == Some(v)))
    };
    if kind == "select" && !allowed(value) {
        return Err(Error::AttributeInvalid(format!("{name}: invalid option")));
    }
    if kind == "multi_select" {
        let check = |s: &str| {
            let v = s.trim();
            if allowed(v) {
                Ok(())
            } else {
                Err(Error::AttributeInvalid(format!(
                    "{name}: invalid option {v}"
                )))
            }
        };
        match serde_json::from_str::<Option<Vec<Option<String>>>>(value) {
            Ok(items) => {
                for item in items.into_iter().flatten() {
                    check(item.as_deref().unwrap_or_default())?;
                }
            }
            Err(_) => value.split(',').try_for_each(check)?,
        }
    }
    Ok(())
}

impl Store {
    pub(crate) async fn sync_attribute_value(
        db: &mut SqliteConnection,
        owner: &str,
        key: &str,
        value: &str,
    ) -> Result<()> {
        require_source(db).await?;
        let id:String=sqlx::query_scalar("SELECT id FROM user_attribute_definitions WHERE key=? AND enabled=1 AND deleted_us IS NULL")
            .bind(key).fetch_optional(&mut *db).await?.ok_or(Error::AttributeNotFound)?;
        save(
            db,
            owner,
            Update {
                values: BTreeMap::from([(id, Some(value.to_string()))]),
            },
        )
        .await
    }
}
