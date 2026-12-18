use super::{Error, Result, Store, definition, pattern, require_source, success};
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::HeaderMap,
    response::Response,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

type Body<T> = std::result::Result<Json<T>, JsonRejection>;

#[derive(Default, Deserialize)]
struct Choice {
    value: Option<String>,
    label: Option<String>,
}
#[derive(Default, Deserialize, Serialize)]
struct Rules {
    min_length: Option<i64>,
    max_length: Option<i64>,
    min: Option<i64>,
    max: Option<i64>,
    pattern: Option<String>,
    message: Option<String>,
}
#[derive(Deserialize)]
pub(in crate::user_directory) struct Fields {
    name: Option<String>,
    description: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    options: Option<Vec<Option<Choice>>>,
    required: Option<bool>,
    enabled: Option<bool>,
    validation: Option<Rules>,
    placeholder: Option<String>,
}
#[derive(Deserialize)]
pub(in crate::user_directory) struct Create {
    key: String,
    #[serde(flatten)]
    fields: Fields,
}
#[derive(Deserialize)]
pub(in crate::user_directory) struct Order {
    ids: Vec<String>,
}

enum Change {
    Create(Create),
    Update(String, Fields),
    Delete(String),
    Order(Order),
}
fn id(raw: &str) -> Result<String> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|u| u.to_string())
        .map_err(|_| Error::Protected("", "Invalid attribute ID"))
}
fn body<T>(payload: Body<T>) -> Result<T> {
    payload
        .map(|v| v.0)
        .map_err(|_| Error::Protected("", "Invalid request"))
}

pub(in crate::user_directory) async fn create(
    State(s): State<Store>,
    h: HeaderMap,
    p: Body<Create>,
) -> Result<Response> {
    write(s, h, || Ok(Change::Create(body(p)?))).await
}
pub(in crate::user_directory) async fn update(
    State(s): State<Store>,
    Path(raw): Path<String>,
    h: HeaderMap,
    p: Body<Fields>,
) -> Result<Response> {
    write(s, h, || Ok(Change::Update(id(&raw)?, body(p)?))).await
}
pub(in crate::user_directory) async fn delete(
    State(s): State<Store>,
    Path(raw): Path<String>,
    h: HeaderMap,
) -> Result<Response> {
    write(s, h, || Ok(Change::Delete(id(&raw)?))).await
}
pub(in crate::user_directory) async fn reorder(
    State(s): State<Store>,
    h: HeaderMap,
    p: Body<Order>,
) -> Result<Response> {
    write(s, h, || Ok(Change::Order(body(p)?))).await
}

async fn write(
    store: Store,
    h: HeaderMap,
    change: impl FnOnce() -> Result<Change>,
) -> Result<Response> {
    let claims = store.admin_claims(&h)?;
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    Store::admin_on(&mut tx, &claims).await?;
    require_source(&mut tx).await?;
    let now =
        chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let result = match change()? {
        Change::Create(input) => insert(&mut tx, input, now).await?,
        Change::Update(id, input) => edit(&mut tx, &id, input, now).await?,
        Change::Delete(id) => archive(&mut tx, &id, now).await?,
        Change::Order(o) => set_order(&mut tx, o, now).await?,
    };
    tx.commit().await?;
    Ok(success(result))
}

fn check_type(t: &str) -> Result<()> {
    if matches!(
        t,
        "text" | "textarea" | "number" | "email" | "url" | "date" | "select" | "multi_select"
    ) {
        Ok(())
    } else {
        Err(Error::Protected(
            "INVALID_ATTRIBUTE_TYPE",
            "invalid attribute type",
        ))
    }
}
fn check_pattern(name: &str, source: Option<&str>) -> Result<()> {
    if let Some(p) = source.map(str::trim).filter(|s| !s.is_empty())
        && pattern::compile(p).is_none()
    {
        return Err(Error::AttributePattern(format!(
            "invalid pattern for {name}"
        )));
    }
    Ok(())
}

fn choices(opts: Vec<Option<Choice>>) -> String {
    json!(
        opts.into_iter()
            .map(|o| {
                let o = o.unwrap_or_default();
                json!({"value":o.value.unwrap_or_default(),"label":o.label.unwrap_or_default()})
            })
            .collect::<Vec<_>>()
    )
    .to_string()
}
fn rules(r: Rules) -> String {
    let mut value = json!(r);
    if let Some(obj) = value.as_object_mut() {
        obj.retain(|_, v| !v.is_null());
    }
    value.to_string()
}
async fn one(db: &mut SqliteConnection, id: &str) -> Result<Value> {
    let row =
        sqlx::query("SELECT * FROM user_attribute_definitions WHERE id=? AND deleted_us IS NULL")
            .bind(id)
            .fetch_optional(db)
            .await?
            .ok_or(Error::AttributeNotFound)?;
    definition(&row)
}
async fn insert(db: &mut SqliteConnection, input: Create, now: i64) -> Result<Value> {
    let f = input.fields;
    let name = f.name.unwrap_or_default();
    let kind = f.kind.unwrap_or_default();
    if input.key.is_empty()
        || input.key.chars().count() > 100
        || name.is_empty()
        || name.chars().count() > 255
        || kind.is_empty()
    {
        return Err(Error::Protected("", "Invalid request"));
    }
    check_type(&kind)?;
    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_attribute_definitions WHERE key=? AND deleted_us IS NULL)").bind(&input.key).fetch_one(&mut *db).await?;
    if exists {
        return Err(Error::AttributeKeyExists);
    }
    let validation = f.validation.unwrap_or_default();
    check_pattern(&name, validation.pattern.as_deref())?;
    let placeholder = f.placeholder.unwrap_or_default();
    // After the request's rune-count checks, Ent also checks byte lengths.
    if input.key.len() > 100 || name.len() > 255 || placeholder.len() > 255 {
        return Err(Error::BatchWrite);
    }
    let no_options = f.options.is_none();
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO user_attribute_definitions(id,key,name,description,type,options,required,validation,placeholder,enabled,created_us,updated_us) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")
        .bind(&id).bind(input.key).bind(name).bind(f.description.unwrap_or_default()).bind(kind).bind(choices(f.options.unwrap_or_default())).bind(f.required.unwrap_or(false)).bind(rules(validation)).bind(placeholder).bind(f.enabled.unwrap_or(false)).bind(now).bind(now).execute(&mut *db).await.map_err(|_|Error::BatchWrite)?;
    let mut row = one(db, &id).await?;
    // POST returns the input slice; later reads normalize a nil slice to [].
    if no_options {
        row["options"] = Value::Null;
    }
    Ok(row)
}
async fn edit(db: &mut SqliteConnection, id: &str, f: Fields, now: i64) -> Result<Value> {
    let old = one(db, id).await?;
    if let Some(t) = &f.kind {
        check_type(t)?;
    }
    let name = f
        .name
        .as_deref()
        .unwrap_or_else(|| old["name"].as_str().unwrap_or_default());
    let p = match &f.validation {
        Some(v) => v.pattern.as_deref(),
        None => old["validation"]["pattern"].as_str(),
    };
    check_pattern(name, p)?;
    if name.is_empty() || name.len() > 255 || f.placeholder.as_ref().is_some_and(|s| s.len() > 255)
    {
        return Err(Error::BatchWrite);
    }
    sqlx::query("UPDATE user_attribute_definitions SET name=coalesce(?,name),description=coalesce(?,description),type=coalesce(?,type),options=coalesce(?,options),required=coalesce(?,required),validation=coalesce(?,validation),placeholder=coalesce(?,placeholder),enabled=coalesce(?,enabled),updated_us=? WHERE id=? AND deleted_us IS NULL")
        .bind(f.name).bind(f.description).bind(f.kind).bind(f.options.map(choices)).bind(f.required).bind(f.validation.map(rules)).bind(f.placeholder).bind(f.enabled).bind(now).bind(id).execute(&mut *db).await.map_err(|_|Error::BatchWrite)?;
    one(db, id).await
}
async fn archive(db: &mut SqliteConnection, id: &str, now: i64) -> Result<Value> {
    one(db, id).await?;
    sqlx::query("DELETE FROM user_attribute_values WHERE attribute_id=?")
        .bind(id)
        .execute(&mut *db)
        .await
        .map_err(|_| Error::BatchWrite)?;
    sqlx::query("UPDATE user_attribute_definitions SET deleted_us=?, updated_us=? WHERE id=? AND deleted_us IS NULL").bind(now).bind(now).bind(id).execute(db).await.map_err(|_|Error::BatchWrite)?;
    Ok(json!({"message":"Attribute definition deleted successfully"}))
}
async fn set_order(db: &mut SqliteConnection, input: Order, now: i64) -> Result<Value> {
    let orders: BTreeMap<_, _> = input
        .ids
        .into_iter()
        .enumerate()
        .map(|(index, id)| (id, index as i64))
        .collect();
    for (id, rank) in orders {
        let changed=sqlx::query("UPDATE user_attribute_definitions SET display_order=?,updated_us=? WHERE id=? AND deleted_us IS NULL").bind(rank).bind(now).bind(id).execute(&mut *db).await.map_err(|_|Error::BatchWrite)?;
        if changed.rows_affected() != 1 {
            return Err(Error::AttributeNotFound);
        }
    }
    Ok(json!({"message":"Reorder successful"}))
}

impl Store {
    pub(crate) async fn ensure_sync_attribute(
        db: &mut SqliteConnection,
        key: &str,
        name: &str,
        kind: &str,
        description: &str,
    ) -> Result<()> {
        require_source(db).await?;
        if key.is_empty() || key.len() > 100 || name.is_empty() || name.len() > 255 {
            return Err(Error::BatchWrite);
        }
        let now =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
        sqlx::query("INSERT INTO user_attribute_definitions(id,key,name,description,type,options,validation,placeholder,enabled,created_us,updated_us)
            VALUES(?,?,?,?,?,'[]','{}','',1,?,?)
            ON CONFLICT(key) WHERE deleted_us IS NULL DO UPDATE SET name=excluded.name,updated_us=excluded.updated_us
            WHERE user_attribute_definitions.name<>excluded.name")
            .bind(uuid::Uuid::now_v7().to_string()).bind(key).bind(name).bind(description).bind(kind).bind(now).bind(now).execute(db).await?;
        Ok(())
    }
}
