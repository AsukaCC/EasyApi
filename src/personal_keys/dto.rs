use super::{Error, INVALID, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value, json};
use std::net::IpAddr;

#[derive(Serialize, Deserialize)]
pub(super) struct Create {
    pub name: String,
    pub group_id: Option<String>,
    pub group_ids: Option<Vec<String>>,
    pub custom_key: Option<String>,
    pub expires_in_days: Option<u32>,
    #[serde(flatten)]
    pub policy: Policy,
}
#[derive(Serialize, Deserialize, Default, PartialEq)]
pub(super) struct Policy {
    pub ip_whitelist: Option<Vec<String>>,
    pub ip_blacklist: Option<Vec<String>>,
    pub quota: Option<Number>,
    pub rate_limit_5h: Option<Number>,
    pub rate_limit_1d: Option<Number>,
    pub rate_limit_7d: Option<Number>,
}
impl Policy {
    pub fn value(&self) -> Value {
        json!({"ip_whitelist":self.ip_whitelist,"ip_blacklist":self.ip_blacklist,"quota":self.quota,"rate_limit_5h":self.rate_limit_5h,"rate_limit_1d":self.rate_limit_1d,"rate_limit_7d":self.rate_limit_7d})
    }
    fn validate_limits(&mut self) -> Result<()> {
        for n in [
            &mut self.quota,
            &mut self.rate_limit_5h,
            &mut self.rate_limit_1d,
            &mut self.rate_limit_7d,
        ]
        .into_iter()
        .flatten()
        {
            *n = crate::groups::key_limit(n).ok_or(INVALID)?;
        }
        Ok(())
    }
    pub fn validate_ips(&self) -> Result<()> {
        if self
            .ip_whitelist
            .iter()
            .flatten()
            .chain(self.ip_blacklist.iter().flatten())
            .any(|ip| !valid_ip(ip))
        {
            return Err(Error::Contract(
                400,
                "INVALID_IP_PATTERN",
                "invalid IP or CIDR pattern",
            ));
        }
        Ok(())
    }
    pub fn patch(&mut self, update: Policy) {
        if let Some(ips) = update.ip_whitelist {
            self.ip_whitelist = (!ips.is_empty()).then_some(ips);
        }
        if let Some(ips) = update.ip_blacklist {
            self.ip_blacklist = (!ips.is_empty()).then_some(ips);
        }
        if update.quota.is_some() {
            self.quota = update.quota;
        }
        if update.rate_limit_5h.is_some() {
            self.rate_limit_5h = update.rate_limit_5h;
        }
        if update.rate_limit_1d.is_some() {
            self.rate_limit_1d = update.rate_limit_1d;
        }
        if update.rate_limit_7d.is_some() {
            self.rate_limit_7d = update.rate_limit_7d;
        }
    }
}
fn valid_ip(s: &str) -> bool {
    let (ip, bits) = s.split_once('/').map_or((s, None), |(ip, n)| (ip, Some(n)));
    let Ok(ip) = ip.parse::<IpAddr>() else {
        return false;
    };
    bits.is_none_or(|n| {
        !n.is_empty()
            && n.bytes().all(|b| b.is_ascii_digit())
            && n.parse::<u8>()
                .is_ok_and(|v| v <= if ip.is_ipv4() { 32 } else { 128 })
    })
}
fn escaped_name(name: &str) -> Result<String> {
    let name = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;");
    if name.is_empty() || name.len() > 100 {
        return Err(INVALID);
    }
    Ok(name)
}
fn check_groups(group: Option<&str>, ids: &[String]) -> Result<Option<String>> {
    match ids {
        [] => Ok(None),
        [id] => {
            let id = id.trim();
            if id.is_empty() {
                return Err(Error::Contract(
                    400,
                    "",
                    "group_ids contains an empty group id",
                ));
            }
            if group.is_some_and(|g| g.trim() != id) {
                return Err(Error::Contract(
                    400,
                    "",
                    "group_id conflicts with group_ids",
                ));
            }
            Ok(Some(id.to_owned()))
        }
        _ => Err(Error::Contract(
            400,
            "",
            "an API key may be bound to only one group",
        )),
    }
}
impl Create {
    pub fn normalize(mut self) -> Result<Self> {
        self.name = escaped_name(&self.name)?;
        if self.expires_in_days == Some(0) {
            return Err(INVALID);
        }
        if let Some(id) = check_groups(
            self.group_id.as_deref(),
            self.group_ids.take().as_deref().unwrap_or_default(),
        )? {
            self.group_id = Some(id);
        }
        self.group_id = self
            .group_id
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        for v in [
            &mut self.policy.quota,
            &mut self.policy.rate_limit_5h,
            &mut self.policy.rate_limit_1d,
            &mut self.policy.rate_limit_7d,
        ] {
            v.get_or_insert_with(|| 0.into());
        }
        self.policy.validate_limits()?;
        self.policy.validate_ips()?;
        Ok(self)
    }
}

#[derive(Deserialize, Default)]
pub(super) struct Update {
    name: Option<String>,
    status: Option<String>,
    group_id: Option<String>,
    group_ids: Option<Vec<String>>,
    expires_at: Option<String>,
    reset_quota: Option<bool>,
    reset_rate_limit_usage: Option<bool>,
    #[serde(flatten)]
    policy: Policy,
}
pub(super) struct Changes {
    pub name: Option<String>,
    pub status: Option<String>,
    pub group: Option<Option<String>>,
    pub expires: Option<Option<DateTime<Utc>>>,
    pub policy: Policy,
    pub reset_quota: bool,
    pub reset_windows: bool,
}
impl Update {
    pub fn changes(mut self) -> Result<Changes> {
        self.policy.validate_limits()?;
        let status = self.status.filter(|v| !v.is_empty());
        if status
            .as_deref()
            .is_some_and(|s| !matches!(s, "active" | "inactive"))
        {
            return Err(INVALID);
        }
        let group = if let Some(ids) = self.group_ids {
            check_groups(self.group_id.as_deref(), &ids)?;
            // Fixed Go PUT passes a non-nil slice pointer to the service even after
            // normalization clears its contents. POST and the Vue group_id path differ.
            Some(None)
        } else {
            self.group_id.map(Some)
        };
        let expires = self
            .expires_at
            .map(|s| {
                if s.is_empty() {
                    Ok(None)
                } else {
                    DateTime::parse_from_rfc3339(&s)
                        .map(|d| Some(d.with_timezone(&Utc)))
                        .map_err(|_| Error::Contract(400, "", "Invalid expires_at format"))
                }
            })
            .transpose()?;
        Ok(Changes {
            name: self
                .name
                .filter(|s| !s.is_empty())
                .map(|s| escaped_name(&s))
                .transpose()?,
            status,
            group,
            expires,
            policy: self.policy,
            reset_quota: self.reset_quota.unwrap_or(false),
            reset_windows: self.reset_rate_limit_usage.unwrap_or(false),
        })
    }
}
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Filters {
    pub page: String,
    pub page_size: String,
    pub limit: String,
    pub search: String,
    pub status: String,
    pub group_id: String,
    pub sort_by: Option<String>,
    pub sort_order: String,
}
