mod menu;
use super::Error;
use crate::Store;
use menu::{Endpoint, Item};
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;
use std::collections::HashMap;

impl Store {
    pub const PLATFORM_PRESENTATION_KEYS: [&'static str; 11] = [
        "theme_accent",
        "site_logo",
        "contact_info",
        "doc_url",
        "home_content",
        "compact_home_enabled",
        "hide_ccs_import_button",
        "table_default_page_size",
        "table_page_size_options",
        "custom_menu_items",
        "custom_endpoints",
    ];

    pub(crate) async fn page_visible(&self, slug: &str, admin: bool) -> Result<bool, sqlx::Error> {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT value FROM platform_presentation_settings WHERE name='custom_menu_items'",
        )
        .fetch_optional(&self.0)
        .await?;
        let items: Vec<Item> =
            serde_json::from_str(raw.as_deref().unwrap_or("[]")).unwrap_or_default();
        Ok(items
            .iter()
            .find(|item| item.slug() == Some(slug))
            .is_some_and(|item| admin || item.visibility != "admin"))
    }
}

fn accent(raw: &str) -> String {
    let digits = raw.trim().strip_prefix('#').unwrap_or("");
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return "#0a84ff".into();
    }
    match digits.len() {
        3 => format!(
            "#{}",
            digits
                .to_ascii_lowercase()
                .chars()
                .flat_map(|c| [c, c])
                .collect::<String>()
        ),
        6 => format!("#{}", digits.to_ascii_lowercase()),
        _ => "#0a84ff".into(),
    }
}

fn size(value: i64) -> i64 {
    if (5..=1000).contains(&value) {
        value
    } else {
        20
    }
}

fn options(mut values: Vec<i64>) -> Vec<i64> {
    values.retain(|n| (5..=1000).contains(n));
    values.sort_unstable();
    values.dedup();
    if values.is_empty() {
        vec![10, 20, 50]
    } else {
        values
    }
}

pub(super) async fn read(
    db: &mut SqliteConnection,
    admin: bool,
) -> Result<Map<String, Value>, Error> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name,value FROM platform_presentation_settings")
            .fetch_all(db)
            .await?;
    let stored: HashMap<_, _> = rows.into_iter().collect();
    let mut fields = Map::new();
    for name in Store::PLATFORM_PRESENTATION_KEYS {
        let raw = stored.get(name).map(String::as_str).unwrap_or_default();
        let value = match name {
            "theme_accent" => json!(accent(raw)),
            "compact_home_enabled" | "hide_ccs_import_button" => json!(raw == "true"),
            "table_default_page_size" => json!(size(raw.trim().parse().unwrap_or(20))),
            "table_page_size_options" => json!(options(
                serde_json::from_str(
                    stored
                        .get(name)
                        .map(String::as_str)
                        .unwrap_or("[10,20,50,100]")
                )
                .unwrap_or_default()
            )),
            "custom_menu_items" => {
                let mut items: Vec<Item> = serde_json::from_str(raw).unwrap_or_default();
                if !admin {
                    items.retain(|item| item.visibility != "admin");
                }
                json!(items)
            }
            "custom_endpoints" => {
                json!(serde_json::from_str::<Vec<Endpoint>>(raw).unwrap_or_default())
            }
            _ => json!(raw),
        };
        fields.insert(name.into(), value);
    }
    Ok(fields)
}

pub(super) type Patch = Vec<(&'static str, Value)>;

pub(super) fn take_changes(body: &mut Map<String, Value>) -> Result<Patch, Error> {
    let mut patch = Vec::new();
    for name in Store::PLATFORM_PRESENTATION_KEYS {
        let Some(value) = body.remove(name).filter(|v| !v.is_null()) else {
            continue;
        };
        let normalized = match name {
            "custom_menu_items" => {
                let mut items: Vec<Item> =
                    serde_json::from_value(value).map_err(|_| Error::BadInput)?;
                menu::validate_items(&mut items)?;
                json!(items)
            }
            "custom_endpoints" => {
                let items: Vec<Endpoint> =
                    serde_json::from_value(value).map_err(|_| Error::BadInput)?;
                menu::validate_endpoints(&items)?;
                json!(items)
            }
            "theme_accent" => json!(accent(value.as_str().ok_or(Error::BadInput)?)),
            "compact_home_enabled" | "hide_ccs_import_button" => {
                json!(value.as_bool().ok_or(Error::BadInput)?)
            }
            "table_default_page_size" => {
                let n = value.as_i64().ok_or(Error::BadInput)?;
                if n <= 0 {
                    continue;
                }
                json!(size(n))
            }
            "table_page_size_options" => json!(options(
                serde_json::from_value(value).map_err(|_| Error::BadInput)?
            )),
            _ if value.is_string() => value,
            _ => return Err(Error::BadInput),
        };
        patch.push((name, normalized));
    }
    Ok(patch)
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    before: &Map<String, Value>,
    patch: &Patch,
) -> Result<Vec<&'static str>, Error> {
    let mut fields = Vec::new();
    for &(name, ref value) in patch {
        if before.get(name) == Some(value) {
            continue;
        }
        let raw = value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string());
        sqlx::query("INSERT INTO platform_presentation_settings(name,value) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value")
            .bind(name).bind(raw).execute(&mut *db).await?;
        fields.push(name);
    }
    Ok(fields)
}
