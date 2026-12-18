use super::super::Error;
use crate::mcp_config::valid_panel_frontend_url;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Item {
    id: String,
    label: String,
    icon_svg: String,
    url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    page_slug: String,
    pub(super) visibility: String,
    sort_order: i64,
}

impl Item {
    pub(super) fn slug(&self) -> Option<&str> {
        if self.page_slug.is_empty() {
            self.url.strip_prefix("md:")
        } else {
            Some(&self.page_slug)
        }
    }
}

pub(super) fn validate_items(items: &mut [Item]) -> Result<(), Error> {
    if items.len() > 20 {
        return Err(Error::Platform(
            "Too many custom menu items (max 20)".into(),
        ));
    }
    let mut ids = HashSet::new();
    for item in items {
        let url = item.url.trim();
        let problem = if item.label.trim().is_empty() {
            Some("Custom menu item label is required")
        } else if item.label.len() > 50 {
            Some("Custom menu item label is too long (max 50 characters)")
        } else if url == "md:" {
            Some("Custom menu item markdown slug cannot be empty (use md:slug format)")
        } else if url.is_empty() {
            Some("Custom menu item URL is required (use md:slug for markdown pages)")
        } else if !url.starts_with("md:") && item.url.len() > 2048 {
            Some("Custom menu item URL is too long (max 2048 characters)")
        } else if !url.starts_with("md:") && !valid_panel_frontend_url(url) {
            Some("Custom menu item URL must be an absolute http(s) URL or md:<slug>")
        } else if !matches!(item.visibility.as_str(), "user" | "admin") {
            Some("Custom menu item visibility must be 'user' or 'admin'")
        } else if item.icon_svg.len() > 10240 {
            Some("Custom menu item icon SVG is too large (max 10KB)")
        } else {
            None
        };
        if let Some(message) = problem {
            return Err(Error::Platform(message.into()));
        }
        if item.id.trim().is_empty() {
            let mut bytes = [0u8; 8];
            getrandom::fill(&mut bytes).map_err(|_| Error::Unavailable)?;
            item.id = hex::encode(bytes);
        } else if item.id.len() > 32 {
            return Err(Error::Platform(
                "Custom menu item ID is too long (max 32 characters)".into(),
            ));
        } else if !item
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(Error::Platform("Custom menu item ID contains invalid characters (only a-z, A-Z, 0-9, - and _ are allowed)".into()));
        }
        if !ids.insert(item.id.clone()) {
            return Err(Error::Platform(format!(
                "Duplicate custom menu item ID: {}",
                item.id
            )));
        }
    }
    Ok(())
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Endpoint {
    name: String,
    endpoint: String,
    description: String,
}

pub(super) fn validate_endpoints(items: &[Endpoint]) -> Result<(), Error> {
    if items.len() > 10 {
        return Err(Error::Platform("Too many custom endpoints (max 10)".into()));
    }
    for item in items {
        let problem = if item.name.trim().is_empty() {
            Some("Custom endpoint name is required")
        } else if item.name.len() > 50 {
            Some("Custom endpoint name is too long (max 50 characters)")
        } else if item.endpoint.trim().is_empty() {
            Some("Custom endpoint URL is required")
        } else if item.endpoint.len() > 2048 {
            Some("Custom endpoint URL is too long (max 2048 characters)")
        } else if !valid_panel_frontend_url(item.endpoint.trim()) {
            Some("Custom endpoint URL must be an absolute http(s) URL")
        } else if item.description.len() > 200 {
            Some("Custom endpoint description is too long (max 200 characters)")
        } else {
            None
        };
        if let Some(message) = problem {
            return Err(Error::Platform(message.into()));
        }
    }
    Ok(())
}
