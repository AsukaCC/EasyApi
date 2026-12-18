use super::Error;
use crate::Store;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value, json};
use sqlx::SqliteConnection;
use std::collections::HashMap;

const VISIBLE: [&str; 6] = ["email", "oidc", "wechat", "github", "google", "dingtalk"];
const FORCE_EMAIL: &str = "force_email_on_third_party_signup";
mod write;
pub(super) use write::{quotas as validated_quotas, subscriptions as validated_subscriptions};
pub(super) use write::{save, take_changes};
const FIELDS: [&str; 7] = [
    "balance",
    "bonus_validity_days",
    "concurrency",
    "subscriptions",
    "grant_on_signup",
    "grant_on_first_bind",
    "platform_quotas",
];

impl Store {
    pub fn auth_source_setting_names() -> impl Iterator<Item = String> {
        VISIBLE
            .into_iter()
            .chain(["linuxdo"])
            .flat_map(|provider| {
                FIELDS
                    .into_iter()
                    .map(move |field| format!("auth_source_default_{provider}_{field}"))
            })
            .chain(std::iter::once(FORCE_EMAIL.to_owned()))
    }
}

#[derive(Deserialize)]
struct Subscription {
    group_id: Option<String>,
    validity_days: Option<i64>,
}

pub(super) fn subscriptions(raw: &str) -> Value {
    let items = serde_json::from_str::<Vec<Option<Subscription>>>(raw).unwrap_or_default();
    Value::Array(
        items
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let group = item.group_id.filter(|id| !id.is_empty())?;
                let days = item.validity_days.filter(|days| *days > 0)?;
                Some(json!({"group_id":group,"validity_days":days.min(36500)}))
            })
            .collect(),
    )
}

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct Quota {
    pub(super) daily: Option<Number>,
    pub(super) weekly: Option<Number>,
    pub(super) monthly: Option<Number>,
}

pub(super) async fn admin_fields(conn: &mut SqliteConnection) -> Result<Map<String, Value>, Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM auth_source_default_settings")
            .fetch_all(conn)
            .await?;
    let settings: HashMap<_, _> = rows.into_iter().collect();
    let mut fields = Map::new();
    fields.insert(
        FORCE_EMAIL.into(),
        Value::Bool(settings.get(FORCE_EMAIL).is_some_and(|v| v == "true")),
    );
    for provider in VISIBLE {
        for field in FIELDS {
            let name = format!("auth_source_default_{provider}_{field}");
            let raw = settings.get(&name).map(String::as_str).unwrap_or_default();
            let value = match field {
                "balance" => Value::Number(raw.trim().parse().unwrap_or_else(|_| Number::from(0))),
                "bonus_validity_days" => {
                    json!(raw.trim().parse::<i64>().unwrap_or_default().max(0))
                }
                "concurrency" => json!(raw.trim().parse::<i64>().unwrap_or(5)),
                "subscriptions" => subscriptions(raw),
                "platform_quotas" => {
                    json!(super::signup_quotas::parsed(raw))
                }
                "grant_on_signup" | "grant_on_first_bind" => Value::Bool(raw == "true"),
                _ => unreachable!(),
            };
            fields.insert(name, value);
        }
    }
    Ok(fields)
}
