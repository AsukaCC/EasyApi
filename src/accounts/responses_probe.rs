use super::{Result, crypto, models, record_change};
use crate::Store;
use reqwest::Url;
use serde_json::{Map, Value, json};
use std::time::Duration;

const SUPPORTED: &str = "openai_responses_supported";

fn verdict(status: u16, body: &[u8]) -> Option<bool> {
    if !(200..300).contains(&status) {
        return Some(!matches!(status, 404 | 405));
    }
    let doc: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    match doc["status"].as_str().map(str::trim) {
        Some("failed") => None,
        Some("incomplete")
            if doc["incomplete_details"]["reason"].as_str().map(str::trim)
                == Some("max_output_tokens") =>
        {
            None
        }
        _ => Some(doc["output"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|v| v["type"].as_str().map(str::trim) == Some("function_call"))
        })),
    }
}

pub(super) fn uses_chat(extra: Option<&Map<String, Value>>) -> bool {
    let Some(extra) = extra else {
        return false;
    };
    match extra.get(super::bulk_openai::MODE).and_then(Value::as_str) {
        Some("force_chat_completions") => true,
        Some("force_responses") => false,
        _ => extra.get(SUPPORTED).and_then(Value::as_bool) == Some(false),
    }
}

pub(super) fn endpoint(
    policy: &crate::gemini_config::UpstreamPolicy,
    credentials: &Map<String, Value>,
    path: &str,
) -> Option<Url> {
    let base = credentials
        .get("base_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("https://api.openai.com");
    Some(models::openai_endpoint(policy.validated_base(base)?, path))
}

async fn request(
    store: &Store,
    credentials: &Map<String, Value>,
    builder: reqwest::ClientBuilder,
) -> Option<(u16, bool)> {
    let key = credentials.get("api_key")?.as_str()?.trim();
    if key.is_empty() {
        return None;
    }
    let url = endpoint(&store.8.url_allowlist, credentials, "/responses")?;
    let client =
        models::check_destination(builder, &url, store.8.url_allowlist.allow_private_hosts)
            .await
            .ok()?;
    let model = credentials
        .get("model_mapping")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|map| map.values())
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains('*'))
        .min()
        .unwrap_or("gpt-5.6-sol");
    let body = json!({"model":model,"input":[{"role":"user","content":[{"type":"input_text","text":"Call the probe_ping function with ok=true to acknowledge readiness. You must use the tool."}]}],
        "tools":[{"type":"function","name":"probe_ping","description":"Capability probe. Call to acknowledge.","parameters":{"type":"object","properties":{"ok":{"type":"boolean"}},"required":["ok"]}}],
        "tool_choice":"required","stream":false,"max_output_tokens":512});
    let mut response = client
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?
        .post(url)
        .bearer_auth(key)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .headers(super::header_overrides::effective(credentials))
        .body(body.to_string())
        .send()
        .await
        .ok()?;
    let mut bytes = Vec::new();
    const LIMIT: usize = 256 * 1024;
    while bytes.len() < LIMIT {
        let Some(chunk) = response.chunk().await.ok()? else {
            break;
        };
        bytes.extend_from_slice(&chunk[..chunk.len().min(LIMIT - bytes.len())]);
    }
    let status = response.status().as_u16();
    verdict(status, &bytes).map(|supported| (status, supported))
}

fn automatic(extra: Option<&Map<String, Value>>) -> bool {
    !matches!(
        extra
            .and_then(|m| m.get(super::bulk_openai::MODE))
            .and_then(Value::as_str)
            .map(str::trim),
        Some("force_responses" | "force_chat_completions")
    )
}

#[derive(sqlx::FromRow)]
struct ProbeAccount {
    envelope: Vec<u8>,
    credential_tag: Vec<u8>,
    proxy_id: Option<String>,
}

async fn run(store: &Store, id: &str) -> Result<()> {
    const LOAD: &str = "SELECT d.envelope,d.credential_tag,a.proxy_id FROM managed_upstream_accounts a JOIN upstream_account_data d ON d.account_id=a.id WHERE a.id=? AND a.deleted_at IS NULL AND a.platform='openai' AND a.account_type='apikey'";
    let mut read = store.0.begin().await?;
    let Some(before) = sqlx::query_as::<_, ProbeAccount>(LOAD)
        .bind(id)
        .fetch_optional(&mut *read)
        .await?
    else {
        return Ok(());
    };
    let private = crypto::open(&store.1, id, &before.envelope)?;
    if !automatic(private.extra.as_ref()) {
        return Ok(());
    }
    let (endpoint_tag, builder) =
        crate::proxies::privacy_client_on(&mut read, &store.1, before.proxy_id.as_deref()).await?;
    read.commit().await?;
    let Some(builder) = builder else {
        return Ok(());
    };
    let Ok(Some((status, supported))) = tokio::time::timeout(
        Duration::from_secs(15),
        request(store, &private.credentials, builder),
    )
    .await
    else {
        return Ok(());
    };

    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let Some(current) = sqlx::query_as::<_, ProbeAccount>(LOAD)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(());
    };
    if current.credential_tag != before.credential_tag || current.proxy_id != before.proxy_id {
        return Ok(());
    }
    if let Some(proxy_id) = current.proxy_id.as_deref() {
        let current_tag = crate::proxies::migration_proxy_tag(&mut tx, &store.1, proxy_id).await?;
        if Some(&current_tag) != endpoint_tag.as_ref() {
            return Ok(());
        }
    }
    let mut latest = crypto::open(&store.1, id, &current.envelope)?;
    if !automatic(latest.extra.as_ref())
        || latest.extra.as_ref().and_then(|m| m.get(SUPPORTED))
            != private.extra.as_ref().and_then(|m| m.get(SUPPORTED))
    {
        return Ok(());
    }
    latest
        .extra
        .get_or_insert_with(Map::new)
        .insert(SUPPORTED.into(), supported.into());
    sqlx::query("UPDATE upstream_account_data SET envelope=?,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?")
        .bind(crypto::seal(&store.1,id,&latest)?).bind(id).execute(&mut *tx).await?;
    record_change(&mut tx, id).await?;
    tx.commit().await?;
    store.log_responses_probe(id, status, supported);
    Ok(())
}

pub(super) fn schedule(store: &Store, id: String) {
    let store = store.clone();
    tokio::spawn(async move {
        if run(&store, &id).await.is_err() {
            store.log_warning("service.openai_probe", "probe_storage_failed");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inconclusive_replies_preserve_the_previous_observation() {
        assert_eq!(
            verdict(
                200,
                br#"{"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}"#
            ),
            None
        );
        assert_eq!(verdict(200, br#"{"status":"failed"}"#), None);
        assert_eq!(
            verdict(200, br#"{"output":[{"type":"function_call"}]}"#),
            Some(true)
        );
        assert_eq!(
            verdict(
                200,
                br#"{"status":"completed","output":[{"type":"reasoning"}]}"#
            ),
            Some(false)
        );
        assert_eq!(verdict(404, b""), Some(false));
        assert_eq!(verdict(405, b""), Some(false));
        assert_eq!(verdict(503, b""), Some(true));
    }
}
