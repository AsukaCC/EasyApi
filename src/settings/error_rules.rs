use super::{Admin, Error, Store, ok};
use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;

#[derive(Deserialize, Serialize)]
pub(crate) struct Config {
    name: String,
    enabled: bool,
    priority: i64,
    error_codes: Vec<i64>,
    keywords: Vec<String>,
    match_mode: String,
    platforms: Vec<String>,
    pub(crate) passthrough_code: bool,
    pub(crate) response_code: Option<i64>,
    pub(crate) passthrough_body: bool,
    pub(crate) custom_message: Option<String>,
    pub(crate) skip_monitoring: bool,
    description: Option<String>,
}
#[cfg(feature = "legacy-postgres")]
impl Store {
    pub fn legacy_error_rule_config(mut value: Value) -> anyhow::Result<Value> {
        for field in ["error_codes", "keywords", "platforms"] {
            if value.get(field) == Some(&Value::Null) {
                value[field] = json!([]);
            }
        }
        let config: Config = serde_json::from_value(value.clone())
            .map_err(|_| anyhow::anyhow!("invalid legacy error rule field type"))?;
        config
            .validate()
            .map_err(|_| anyhow::anyhow!("invalid legacy error rule configuration"))?;
        anyhow::ensure!(
            serde_json::to_value(config)? == value,
            "unsupported legacy error rule fields"
        );
        Ok(value)
    }
}
impl Config {
    fn validate(&self) -> Result<(), Error> {
        let msg = if self.name.is_empty() {
            "name: name is required"
        } else if !matches!(self.match_mode.as_str(), "any" | "all") {
            "match_mode: match_mode must be 'any' or 'all'"
        } else if self.error_codes.is_empty() && self.keywords.is_empty() {
            "conditions: at least one error_code or keyword is required"
        } else if !self.passthrough_code && self.response_code.unwrap_or(0) <= 0 {
            "response_code: response_code is required when passthrough_code is false"
        } else if !self.passthrough_body && self.custom_message.as_deref().unwrap_or("").is_empty()
        {
            "custom_message: custom_message is required when passthrough_body is false"
        } else {
            return Ok(());
        };
        Err(Error::RuleInput(msg))
    }
    fn matches(&self, platform: &str, status: u16, body_lower: &str) -> bool {
        if !self.platforms.is_empty()
            && !self
                .platforms
                .iter()
                .any(|p| p.eq_ignore_ascii_case(platform))
        {
            return false;
        }
        let code = self.error_codes.contains(&i64::from(status));
        let keyword = self
            .keywords
            .iter()
            .any(|k| body_lower.contains(&k.to_lowercase()));
        if self.match_mode == "all" {
            (self.error_codes.is_empty() || code) && (self.keywords.is_empty() || keyword)
        } else {
            code || keyword
        }
    }
}
pub(crate) async fn active(store: &Store) -> Result<Vec<Config>, sqlx::Error> {
    let rules: Vec<String> = sqlx::query_scalar(
        "SELECT config FROM error_passthrough_rules WHERE enabled=1 ORDER BY priority,id",
    )
    .fetch_all(&store.0)
    .await?;
    rules
        .iter()
        .map(|raw| serde_json::from_str(raw).map_err(|e| sqlx::Error::Decode(Box::new(e))))
        .collect()
}
pub(crate) fn matched<'a>(
    rules: &'a [Config],
    platform: &str,
    status: u16,
    body: &[u8],
) -> Option<&'a Config> {
    let lower = String::from_utf8_lossy(&body[..body.len().min(8192)]).to_lowercase();
    rules.iter().find(|r| r.matches(platform, status, &lower))
}

#[derive(Serialize)]
struct Rule {
    id: String,
    #[serde(flatten)]
    config: Config,
    created_at: String,
    updated_at: String,
}
type Row = (String, String, String, String);
impl TryFrom<Row> for Rule {
    type Error = Error;
    fn try_from((id, config, created_at, updated_at): Row) -> Result<Self, Error> {
        Ok(Self {
            id,
            config: serde_json::from_str(&config).map_err(|_| Error::Unavailable)?,
            created_at,
            updated_at,
        })
    }
}
type Body = Result<Json<Map<String, Value>>, JsonRejection>;
type Reply = Result<Json<Value>, Error>;
fn rule_id(id: &str) -> Result<String, Error> {
    uuid::Uuid::parse_str(id)
        .map(|id| id.to_string())
        .map_err(|_| Error::RuleInput("Invalid rule ID"))
}
fn apply(existing: Option<&Config>, input: Body) -> Result<Config, Error> {
    let Json(mut patch) =
        input.map_err(|_| Error::RuleInput("Invalid request: invalid JSON body"))?;
    if existing.is_none() && patch.get("match_mode") == Some(&json!("")) {
        patch.remove("match_mode");
    }
    let mut config = match existing {
        Some(c) => serde_json::to_value(c).map_err(|_| Error::Unavailable)?,
        None => {
            json!({"name":"","enabled":true,"priority":0,"error_codes":[],"keywords":[],"platforms":[],"match_mode":"any","passthrough_code":true,"passthrough_body":true,"skip_monitoring":false})
        }
    };
    for (key, value) in patch {
        if !value.is_null() {
            config[key] = value
        }
    }
    let config: Config = serde_json::from_value(config)
        .map_err(|_| Error::RuleInput("Invalid request: invalid field type"))?;
    config.validate()?;
    Ok(config)
}
async fn find(db: &mut SqliteConnection, id: &str) -> Result<Rule, Error> {
    sqlx::query_as::<_, Row>(
        "SELECT id,config,created_at,updated_at FROM error_passthrough_rules WHERE id=?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(Error::RuleMissing)?
    .try_into()
}
async fn save(store: &Store, id: Option<String>, body: Body) -> Result<Rule, Error> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let previous = match id {
        Some(id) => Some(find(&mut tx, &id).await?),
        None => None,
    };
    let config = apply(previous.as_ref().map(|r| &r.config), body)?;
    let encoded = serde_json::to_string(&config).map_err(|_| Error::Unavailable)?;
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339();
    let rule = if let Some(mut rule) = previous {
        rule.config = config;
        rule.updated_at = now;
        sqlx::query("UPDATE error_passthrough_rules SET config=?,updated_at=? WHERE id=?")
            .bind(&encoded)
            .bind(&rule.updated_at)
            .bind(&rule.id)
            .execute(&mut *tx)
            .await?;
        rule
    } else {
        let rule = Rule {
            id: uuid::Uuid::now_v7().to_string(),
            config,
            created_at: now.clone(),
            updated_at: now,
        };
        sqlx::query(
            "INSERT INTO error_passthrough_rules(id,config,created_at,updated_at) VALUES(?,?,?,?)",
        )
        .bind(&rule.id)
        .bind(&encoded)
        .bind(&rule.created_at)
        .bind(&rule.updated_at)
        .execute(&mut *tx)
        .await?;
        rule
    };
    tx.commit().await?;
    Ok(rule)
}
async fn all(store: &Store) -> Result<Vec<Rule>, Error> {
    let rows = sqlx::query_as::<_, Row>(
        "SELECT id,config,created_at,updated_at FROM error_passthrough_rules ORDER BY priority,id",
    )
    .fetch_all(&store.0)
    .await?;
    rows.into_iter().map(Rule::try_from).collect()
}
async fn remove(store: &Store, id: &str) -> Result<(), Error> {
    let result = sqlx::query("DELETE FROM error_passthrough_rules WHERE id=?")
        .bind(id)
        .execute(&store.0)
        .await?;
    if result.rows_affected() == 0 {
        return Err(Error::RuleMissing);
    }
    Ok(())
}
pub(super) fn routes() -> Router<Store> {
    Router::new()
        .route(
            "/api/v1/admin/error-passthrough-rules",
            get(list).post(create),
        )
        .route(
            "/api/v1/admin/error-passthrough-rules/{id}",
            get(detail).put(update).delete(delete),
        )
}
async fn list(_: Admin, State(store): State<Store>) -> Reply {
    Ok(ok(all(&store).await?))
}
async fn create(_: Admin, State(store): State<Store>, body: Body) -> Reply {
    Ok(ok(save(&store, None, body).await?))
}
async fn update(_: Admin, State(store): State<Store>, Path(id): Path<String>, body: Body) -> Reply {
    Ok(ok(save(&store, Some(rule_id(&id)?), body).await?))
}
async fn detail(_: Admin, State(store): State<Store>, Path(id): Path<String>) -> Reply {
    let mut db = store.0.acquire().await?;
    Ok(ok(find(&mut db, &rule_id(&id)?).await?))
}
async fn delete(_: Admin, State(store): State<Store>, Path(id): Path<String>) -> Reply {
    remove(&store, &rule_id(&id)?).await?;
    Ok(ok(json!({"message":"Rule deleted successfully"})))
}
