//! Each ordinal is written before the probe leaves the service and metered at most once.
use super::{Error, Result, TextTokens};
use crate::Store;
use serde_json::{Map, Value};

pub(super) const VISION: &str = "grok-build-0.1";
pub(super) const MAX_OUTPUT: u64 = 512;

pub(super) fn model(name: &str) -> bool {
    name.rsplit('/')
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase()
        .contains("composer")
}

pub(super) fn image(part: &Value) -> Option<&str> {
    if !part["type"]
        .as_str()?
        .trim()
        .eq_ignore_ascii_case("image_url")
    {
        return None;
    }
    let field = &part["image_url"];
    field
        .as_str()
        .or_else(|| field["url"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !super::json_body::empty_base64(s))
}

pub(super) fn image_count(body: &Map<String, Value>) -> usize {
    body.get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|m| m["content"].as_array().into_iter().flatten())
        .filter(|p| image(p).is_some())
        .count()
}

pub(super) async fn begin(store: &Store, receipt: &str, index: i64) -> Result<()> {
    sqlx::query("INSERT INTO grok_composer_probes(receipt_id,ordinal) VALUES(?,?)")
        .bind(receipt)
        .bind(index)
        .execute(&store.0)
        .await?;
    Ok(())
}

pub(super) async fn record(
    store: &Store,
    receipt: &str,
    index: i64,
    reported: bool,
    usage: TextTokens,
) -> Result<()> {
    let saved = sqlx::query(
        "UPDATE grok_composer_probes SET usage_reported=?,input_tokens=?,output_tokens=?,
         cached_tokens=?,write_tokens=? WHERE receipt_id=? AND ordinal=? AND input_tokens IS NULL",
    )
    .bind(reported)
    .bind(usage.full_input() as i64)
    .bind(usage.output as i64)
    .bind(usage.cached as i64)
    .bind(usage.writes.total)
    .bind(receipt)
    .bind(index)
    .execute(&store.0)
    .await?;
    if saved.rows_affected() != 1 {
        return Err(Error::storage());
    }
    Ok(())
}

// The aggregate is billed as one Composer result. Model limits apply to each upstream request.
pub(super) async fn main_counts(
    db: &mut sqlx::SqliteConnection,
    receipt: &str,
    tokens: TextTokens,
) -> anyhow::Result<(u64, u64)> {
    let (started, measured, input, output): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*),count(input_tokens),coalesce(sum(input_tokens),0),
         coalesce(sum(output_tokens),0) FROM grok_composer_probes WHERE receipt_id=?",
    )
    .bind(receipt)
    .fetch_one(db)
    .await?;
    anyhow::ensure!(started == measured, "incomplete Composer probe receipt");
    let main_input = tokens
        .full_input()
        .checked_sub(input.try_into()?)
        .ok_or_else(|| anyhow::anyhow!("invalid Composer input total"))?;
    let main_output = tokens
        .output
        .checked_sub(output.try_into()?)
        .ok_or_else(|| anyhow::anyhow!("invalid Composer output total"))?;
    Ok((main_input, main_output))
}
