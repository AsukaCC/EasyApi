//! Display-only inputs for enabled channels. No provider credentials are serialized.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Limits {
    pub(crate) daily_limit: Option<serde_json::Number>,
    pub(crate) single_min: Option<serde_json::Number>,
    pub(crate) single_max: Option<serde_json::Number>,
}

#[derive(Serialize, Deserialize)]
pub struct Instance {
    pub id: uuid::Uuid,
    pub sort_order: i64,
    pub payment_mode: String,
}

#[derive(Serialize, Deserialize)]
pub struct Channel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<Instance>,
    pub provider: String,
    pub types: Vec<String>,
    pub currency: String,
    pub names: BTreeMap<String, String>,
    pub limits: BTreeMap<String, Option<Limits>>,
}

impl Channel {
    pub fn new(
        provider: String,
        supported: &str,
        raw_limits: &str,
        currency: &str,
        custom: &str,
    ) -> Self {
        #[derive(Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        #[derive(Default)]
        struct Custom {
            r#type: String,
            display_name: String,
        }
        let types: Vec<String> = supported
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect();
        let mut limits: BTreeMap<String, Option<Limits>> =
            serde_json::from_str(raw_limits).unwrap_or_default();
        limits.retain(|key, _| {
            types.is_empty()
                || types.contains(key)
                || matches!(
                    key.as_str(),
                    "stripe" | "alipay" | "wxpay" | "alipay_direct" | "wxpay_direct"
                )
        });
        let mut names = BTreeMap::new();
        if provider == "easypay" {
            for c in serde_json::from_str::<Vec<Custom>>(custom).unwrap_or_default() {
                let key = c.r#type.trim().to_owned();
                if types.contains(&key) {
                    names
                        .entry(key)
                        .or_insert_with(|| c.display_name.trim().to_owned());
                }
            }
        }
        let code = currency.trim().to_ascii_uppercase();
        let currency = if matches!(provider.trim(), "stripe" | "airwallex")
            && code.len() == 3
            && code.bytes().all(|b| b.is_ascii_uppercase())
        {
            code
        } else {
            "CNY".into()
        };
        Self {
            instance: None,
            provider,
            types,
            currency,
            limits,
            names,
        }
    }
    pub(crate) fn visible(&self, method: &str) -> bool {
        let supported = self.types.iter().any(|t| t.starts_with(method));
        (self.provider.trim() == method && (self.types.is_empty() || supported))
            || (self.provider.trim() == "easypay" && supported)
    }
}

pub(crate) fn source_key(method: &str, source: &str) -> Option<&'static str> {
    match (method, source.trim().to_ascii_lowercase().as_str()) {
        ("alipay", "official" | "official_alipay" | "alipay" | "alipay_direct") => Some("alipay"),
        ("wxpay", "official" | "official_wxpay" | "wxpay" | "wxpay_direct" | "wechat") => {
            Some("wxpay")
        }
        ("alipay", "easypay" | "easypay_alipay") | ("wxpay", "easypay" | "easypay_wxpay") => {
            Some("easypay")
        }
        _ => None,
    }
}

// Only select existing display values. No fee or account balance is calculated here.
fn widest(values: impl Iterator<Item = f64>, minimum: bool) -> f64 {
    values
        .reduce(|a, b| {
            if a == 0.0 || b == 0.0 {
                0.0
            } else if minimum {
                a.min(b)
            } else {
                a.max(b)
            }
        })
        .unwrap_or_default()
}

pub(crate) fn selected_provider(
    channels: &[Channel],
    method: &str,
    source: &str,
) -> Result<Option<&'static str>, ()> {
    let mut providers = channels
        .iter()
        .filter(|c| c.visible(method))
        .map(|c| c.provider.trim());
    if let Some(first) = providers.next()
        && !source.trim().is_empty()
        && providers.any(|other| other != first)
    {
        return source_key(method, source).map(Some).ok_or(());
    }
    Ok(None)
}

fn selected<'a>(
    channels: &'a [Channel],
    method: &str,
    source: &str,
) -> Result<Vec<&'a Channel>, ()> {
    let provider = selected_provider(channels, method, source)?;
    Ok(channels
        .iter()
        .filter(|c| c.visible(method) && provider.is_none_or(|p| c.provider.trim() == p))
        .collect())
}

pub(crate) fn official_alipay(channels: &[Channel], source: &str) -> Option<bool> {
    let matching = selected(channels, "alipay", source).ok()?;
    Some(!matching.is_empty() && matching.iter().all(|c| c.provider.trim() == "alipay"))
}

fn grouped_methods<'a>(
    channels: &'a [Channel],
    alipay_source: &str,
    wxpay_source: &str,
) -> BTreeMap<&'a str, Vec<&'a Channel>> {
    let mut grouped: BTreeMap<&str, Vec<&Channel>> = BTreeMap::new();
    for c in channels {
        if c.provider == "stripe" {
            grouped.entry("stripe").or_default().push(c);
        } else {
            for t in c.types.iter().collect::<BTreeSet<_>>() {
                grouped.entry(t).or_default().push(c);
            }
        }
    }
    if !grouped.is_empty() {
        for (method, source) in [("alipay", alipay_source), ("wxpay", wxpay_source)] {
            let matching = selected(channels, method, source).unwrap_or_default();
            if matching.is_empty() {
                grouped.remove(method);
            } else {
                grouped.insert(method, matching);
            }
        }
    }
    grouped
}

pub(crate) fn method_currency<'a>(
    channels: &'a [Channel],
    alipay: &str,
    wxpay: &str,
    method: &str,
) -> Option<&'a str> {
    let groups = grouped_methods(channels, alipay, wxpay);
    let Some(rows) = groups.get(method) else {
        return Some("CNY");
    };
    let first = rows.first()?;
    rows.iter()
        .all(|c| c.currency == first.currency)
        .then_some(first.currency.as_str())
}

pub(crate) fn supports(c: &Channel, method: &str) -> bool {
    if method == "stripe" {
        return c.provider == "stripe";
    }
    c.types.is_empty()
        || c.types.iter().any(|t| match t.as_str() {
            "alipay_direct" => method == "alipay",
            "wxpay_direct" => method == "wxpay",
            other => other == method,
        })
}

pub fn available(channels: &[Channel], alipay_source: &str, wxpay_source: &str) -> Value {
    let grouped = grouped_methods(channels, alipay_source, wxpay_source);
    let mut methods = BTreeMap::new();
    let mut ranges = Vec::new();
    for (method, rows) in grouped {
        let first = rows[0];
        if rows.iter().any(|r| r.currency != first.currency) {
            continue;
        }
        let bounds: Vec<_> = rows
            .iter()
            .map(|r| r.limits.get(method).cloned().flatten().unwrap_or_default())
            .collect();
        let min = widest(
            bounds.iter().map(|b| {
                b.single_min
                    .as_ref()
                    .and_then(|n| n.as_f64())
                    .unwrap_or_default()
            }),
            true,
        );
        let max = widest(
            bounds.iter().map(|b| {
                b.single_max
                    .as_ref()
                    .and_then(|n| n.as_f64())
                    .unwrap_or_default()
            }),
            false,
        );
        let daily = widest(
            bounds.iter().map(|b| {
                b.daily_limit
                    .as_ref()
                    .and_then(|n| n.as_f64())
                    .unwrap_or_default()
            }),
            false,
        );
        ranges.push((min, max));
        let mut item = json!({"payment_type":method,"currency":first.currency,"fee_rate":0,"single_min":min,"single_max":max,"daily_limit":daily});
        if let Some(name) = rows
            .iter()
            .find_map(|r| r.names.get(method).filter(|n| !n.is_empty()))
        {
            item["display_name"] = json!(name);
        }
        methods.insert(method, item);
    }
    json!({"methods":methods,"global_min":widest(ranges.iter().map(|r|r.0),true),"global_max":widest(ranges.iter().map(|r|r.1),false)})
}
