//! Optional ChatGPT subscription metadata accompanying an OAuth token.
use super::{DateTime, Object, Utc, Value, text};
use crate::accounts::{oauth_response, openai_claims};
use reqwest::Client;
use std::time::{Duration, SystemTime};

const CHECK: &str = "https://chatgpt.com/backend-api/accounts/check/v4-2023-04-27";
const SUBSCRIPTIONS: &str = "https://chatgpt.com/backend-api/subscriptions";

pub(super) struct Info<'a> {
    plan: &'a str,
    expires: &'a str,
    id: &'a str,
}

fn deactivated(row: &Value) -> bool {
    ["deactivated", "is_deactivated", "disabled", "is_disabled"]
        .iter()
        .any(|k| row[k] == true)
        || ["deactivated_at", "disabled_at", "deleted_at"]
            .iter()
            .any(|k| row[k].as_str().is_some_and(|s| !s.trim().is_empty()))
        || ["status", "state"].iter().any(|k| {
            row[k].as_str().is_some_and(|s| {
                matches!(
                    s.trim().to_ascii_lowercase().as_str(),
                    "deactivated" | "disabled" | "deleted" | "inactive" | "suspended"
                )
            })
        })
}

pub(super) fn select<'a>(doc: &'a Value, org: &str, now: DateTime<Utc>) -> Option<Info<'a>> {
    doc["accounts"]
        .as_object()?
        .iter()
        .filter_map(|(key, row)| {
            let account = &row["account"];
            if deactivated(row) || deactivated(account) {
                return None;
            }
            let entitlement = &row["entitlement"];
            let plan = account["plan_type"]
                .as_str()
                .filter(|v| !v.is_empty())
                .or_else(|| {
                    entitlement["subscription_plan"]
                        .as_str()
                        .filter(|v| !v.is_empty())
                })?;
            let expires = entitlement["expires_at"].as_str().unwrap_or("");
            if expires.parse::<DateTime<Utc>>().is_ok_and(|dt| dt <= now) {
                return None;
            }
            let id = account["account_id"]
                .as_str()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .unwrap_or(key.trim());
            let rank = if !org.is_empty() && org == key {
                0
            } else if account["is_default"] == true {
                1
            } else if !plan.eq_ignore_ascii_case("free") {
                2
            } else {
                3
            };
            Some((rank, Info { plan, expires, id }))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, v)| v)
}

// True requests a separate personal subscription lookup, even if the old account had an expiry.
pub(super) fn merge(patch: &mut Object, info: Info<'_>) -> bool {
    let use_plan = text(patch, "plan_type").trim().is_empty() && !info.plan.trim().is_empty();
    if use_plan {
        patch.insert("plan_type".into(), info.plan.into());
    }
    if info.expires.is_empty() {
        return false;
    }
    let id = text(patch, "chatgpt_account_id").trim();
    if !use_plan && !id.is_empty() && !info.id.is_empty() && !id.eq_ignore_ascii_case(info.id) {
        return true;
    }
    patch.insert("subscription_expires_at".into(), info.expires.into());
    false
}

async fn get(client: &Client, url: &str, token: &str, params: &[(&str, &str)]) -> Option<Value> {
    let res = client
        .get(url)
        .query(params)
        .bearer_auth(token)
        .header("origin", "https://chatgpt.com")
        .header("referer", "https://chatgpt.com/")
        .header("accept", "application/json")
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    oauth_response::bounded_json(res).await.ok()
}

pub(in crate::accounts::refresh) async fn enrich(
    client: &Client,
    patch: &mut Object,
) -> &'static str {
    let token = text(patch, "access_token").to_owned();
    let mut org = text(patch, "organization_id").to_owned();
    if org.is_empty()
        && let Some(claims) = openai_claims::decode::<Value>(&token)
    {
        org = claims["https://api.openai.com/auth"]["poid"]
            .as_str()
            .unwrap_or("")
            .to_owned();
    }
    let data = get(client, CHECK, &token, &[]).await;
    let personal_lookup = data
        .as_ref()
        .and_then(|d| select(d, &org, SystemTime::now().into()))
        .is_some_and(|info| merge(patch, info));
    if personal_lookup || text(patch, "subscription_expires_at").trim().is_empty() {
        let id = [
            text(patch, "chatgpt_account_id"),
            text(patch, "organization_id"),
            &org,
        ]
        .into_iter()
        .map(str::trim)
        .find(|v| !v.is_empty());
        if let Some(id) = id
            && let Some(data) = get(client, SUBSCRIPTIONS, &token, &[("account_id", id)]).await
            && let Some(exp) = data["active_until"]
                .as_str()
                .map(str::trim)
                .filter(|s| s.parse::<DateTime<Utc>>().is_ok())
        {
            patch.insert("subscription_expires_at".into(), exp.into());
        }
    }
    crate::accounts::privacy::openai(client, &token).await
}
