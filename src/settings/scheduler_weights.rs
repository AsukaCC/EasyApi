//! Administrator overrides for the deployed OpenAI scheduler.
use super::Error;
use crate::{
    Store,
    gemini_config::scheduler_weights::{PREFIX, SchedulerWeights},
};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use std::collections::BTreeMap;

pub(super) type Patch = BTreeMap<&'static str, String>;

impl Store {
    pub fn openai_scheduler_weight_keys() -> [&'static str; 10] {
        SchedulerWeights::default().entries().map(|(key, _)| key)
    }
}

pub(super) fn take_changes(body: &mut Map<String, Value>) -> Result<Patch, Error> {
    let mut patch = Patch::new();
    for key in Store::openai_scheduler_weight_keys() {
        match body.remove(key) {
            Some(Value::String(s)) => {
                patch.insert(key, s);
            }
            None | Some(Value::Null) => {}
            _ => return Err(Error::BadInput),
        }
    }
    Ok(patch)
}

async fn stored(db: &mut SqliteConnection) -> Result<BTreeMap<String, String>, sqlx::Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM openai_scheduler_weights")
            .fetch_all(db)
            .await?;
    Ok(rows.into_iter().collect())
}

pub(super) async fn panel(
    db: &mut SqliteConnection,
    mut deployment: SchedulerWeights,
) -> Result<BTreeMap<String, String>, sqlx::Error> {
    let mut values = stored(db).await?;
    for (key, base) in deployment.entries() {
        let raw = values.remove(key).unwrap_or_default();
        values.insert(key.into(), raw.trim().into());
        values.insert(
            format!(
                "openai_advanced_scheduler_effective_weight_{}",
                &key[PREFIX.len()..]
            ),
            base.to_string(),
        );
    }
    Ok(values)
}

pub(crate) async fn effective(
    db: &mut SqliteConnection,
    deployment: SchedulerWeights,
) -> Result<SchedulerWeights, sqlx::Error> {
    let values = stored(db).await?;
    let mut weights = deployment;
    for (key, w) in weights.entries() {
        if let Some(parsed) = values.get(key).and_then(|s| parse_weight(s.trim())) {
            *w = parsed;
        }
    }
    Ok(if weights.valid() { weights } else { deployment })
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    mut resolved: SchedulerWeights,
    before: &BTreeMap<String, String>,
    changes: &Patch,
) -> Result<Vec<&'static str>, Error> {
    let mut fields = Vec::new();
    for (key, weight) in resolved.entries() {
        let previous = before.get(key).map_or("", String::as_str);
        let raw = changes.get(key).map_or(previous, String::as_str).trim();
        let normalized = if raw.is_empty() {
            String::new()
        } else {
            *weight = parse_weight(raw).ok_or(Error::InvalidSchedulerWeight(
                "openai advanced scheduler weights must be non-negative numbers or empty",
            ))?;
            weight.to_string()
        };
        if previous != normalized || changes.contains_key(key) {
            sqlx::query("INSERT INTO openai_scheduler_weights(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value WHERE value<>excluded.value")
                .bind(key).bind(&normalized).execute(&mut *db).await?;
        }
        if previous != normalized {
            fields.push(key);
        }
    }
    if !resolved.valid() {
        return Err(Error::InvalidSchedulerWeight(
            "openai advanced scheduler weights must have finite non-zero base and total sums",
        ));
    }
    Ok(fields)
}

fn parse_weight(raw: &str) -> Option<f64> {
    let n = crate::gemini_config::scheduler_weights::parse_number(raw)?;
    (n.is_finite() && n >= 0.0).then_some(n)
}
