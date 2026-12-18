use super::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) fn null_default<'de, D, T>(input: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(input)?.unwrap_or_default())
}

#[derive(Deserialize)]
pub(super) struct Import {
    pub data: Bundle<BackupProxy>,
}
// Field order also defines the Go idempotency fingerprint for account imports.
#[derive(Serialize)]
pub(crate) struct Bundle<P = Proxy, A = Value> {
    #[serde(rename = "type", skip_serializing_if = "String::is_empty")]
    pub(crate) kind: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub(crate) version: i64,
    pub(crate) exported_at: String,
    pub proxies: Vec<P>,
    pub accounts: Vec<A>,
    #[serde(skip_serializing_if = "is_zero")]
    pub(crate) skipped_shadows: i64,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

impl<'de, P, A> Deserialize<'de> for Bundle<P, A>
where
    P: Deserialize<'de> + Default,
    A: Deserialize<'de>,
{
    fn deserialize<D: serde::Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        use serde::de::{Error, IgnoredAny, MapAccess, Visitor};
        struct Header<P, A>(std::marker::PhantomData<(P, A)>);
        impl<'de, P: Deserialize<'de> + Default, A: Deserialize<'de>> Visitor<'de> for Header<P, A> {
            type Value = Bundle<P, A>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a backup object")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                let mut kind = String::new();
                let mut version = 0;
                let mut exported_at = String::new();
                let mut skipped_shadows = 0;
                let mut proxies = None;
                let mut accounts = None;
                while let Some(mut key) = map.next_key::<String>()? {
                    key.make_ascii_lowercase();
                    // Go consumes scalar fields in wire order and ignores null for them.
                    // Each row list must be unambiguous before we associate a receipt.
                    match key.as_str() {
                        "type" => kind = map.next_value::<Option<_>>()?.unwrap_or(kind),
                        "version" => version = map.next_value::<Option<_>>()?.unwrap_or(version),
                        "exported_at" => {
                            exported_at = map.next_value::<Option<_>>()?.unwrap_or(exported_at)
                        }
                        "skipped_shadows" => {
                            skipped_shadows =
                                map.next_value::<Option<_>>()?.unwrap_or(skipped_shadows)
                        }
                        "proxies" if proxies.is_none() => {
                            proxies = Some(map.next_value::<Vec<Option<P>>>()?)
                        }
                        "accounts" if accounts.is_none() => accounts = Some(map.next_value()?),
                        "proxies" => return Err(M::Error::duplicate_field("proxies")),
                        "accounts" => return Err(M::Error::duplicate_field("accounts")),
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                // A null element of a Go struct slice is the zero-value row.
                let proxies = proxies
                    .ok_or_else(|| M::Error::missing_field("proxies"))?
                    .into_iter()
                    .map(Option::unwrap_or_default)
                    .collect();
                Ok(Bundle {
                    kind,
                    version,
                    exported_at,
                    proxies,
                    accounts: accounts.ok_or_else(|| M::Error::missing_field("accounts"))?,
                    skipped_shadows,
                })
            }
        }
        input.deserialize_map(Header(std::marker::PhantomData))
    }
}

impl<P, A> Bundle<P, A> {
    pub fn check(&self) -> Result<()> {
        if !matches!(
            self.kind.as_str(),
            "" | "easysub2api-data" | "sub2api-data" | "sub2api-bundle"
        ) {
            return Err(Error::Bad("unsupported data type"));
        }
        if !matches!(self.version, 0 | 1) {
            return Err(Error::Bad("unsupported data version"));
        }
        if self.proxies.len() + self.accounts.len() > 10000 {
            return Err(Error::TooLarge);
        }
        Ok(())
    }
}
// Match only tags declared by the pinned Go structs. Keys in map-valued
// fields and unknown extensions belong to the producer.
pub(crate) const ACCOUNT_FIELDS: &[&str] = &[
    "name",
    "notes",
    "platform",
    "type",
    "credentials",
    "extra",
    "proxy_key",
    "concurrency",
    "priority",
    "rate_multiplier",
    "expires_at",
    "auto_pause_on_expired",
];
pub(crate) const PROXY_FIELDS: &[&str] = &[
    "proxy_key",
    "name",
    "protocol",
    "host",
    "port",
    "username",
    "password",
    "status",
    "expires_at",
    "fallback_mode",
    "backup_proxy_name",
    "expiry_warn_days",
];

pub(crate) fn fold_backup_fields(value: &mut Value, known: &[&str]) -> Result<()> {
    let Some(fields) = value.as_object_mut() else {
        return Ok(());
    };
    let aliases: Vec<_> = fields
        .keys()
        .filter_map(|name| {
            if !name.bytes().any(|b| b.is_ascii_uppercase()) {
                return None;
            }
            let canonical = known
                .iter()
                .copied()
                .find(|k| name.eq_ignore_ascii_case(k))?;
            Some((name.clone(), canonical))
        })
        .collect();
    for (name, canonical) in aliases {
        if fields.contains_key(canonical) {
            return Err(Error::Bad("Conflicting backup field spellings"));
        }
        let original = fields.remove(&name).expect("collected from this object");
        fields.insert(canonical.to_owned(), original);
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct BackupProxy {
    pub current: Proxy,
    previous: Option<Proxy>,
}

struct BackupFields(&'static [&'static str]);

impl<'de> serde::de::Visitor<'de> for BackupFields {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a backup record")
    }

    fn visit_map<M: serde::de::MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<Value, M::Error> {
        use serde::de::Error;
        let mut fields = serde_json::Map::new();
        while let Some(name) = map.next_key::<String>()? {
            if fields.contains_key(&name)
                && let Some(&field) = self.0.iter().find(|k| name.eq_ignore_ascii_case(k))
            {
                return Err(M::Error::duplicate_field(field));
            }
            fields.insert(name, map.next_value()?);
        }
        Ok(Value::Object(fields))
    }
}

impl<'de> Deserialize<'de> for BackupProxy {
    fn deserialize<D: serde::Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        use serde::de::Error;
        let mut value = input.deserialize_map(BackupFields(PROXY_FIELDS))?;
        // Reconstruct the old case-sensitive decoder only when known proxy fields change spelling.
        let has_alias = value.as_object().is_some_and(|fields| {
            fields.keys().any(|name| {
                name.bytes().any(|b| b.is_ascii_uppercase())
                    && PROXY_FIELDS.iter().any(|k| name.eq_ignore_ascii_case(k))
            })
        });
        let previous = has_alias
            .then(|| Proxy::deserialize(&value))
            .transpose()
            .map_err(D::Error::custom)?;
        fold_backup_fields(&mut value, PROXY_FIELDS)
            .map_err(|_| D::Error::custom("conflicting proxy field spellings"))?;
        let current = serde_json::from_value(value).map_err(D::Error::custom)?;
        Ok(BackupProxy { current, previous })
    }
}

pub(crate) struct BackupAccount(Value);

impl<'de> Deserialize<'de> for BackupAccount {
    fn deserialize<D: serde::Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        use serde::{Deserializer, de::Error};
        let raw = <&serde_json::value::RawValue>::deserialize(input)?;
        let value = if raw.get().starts_with('{') {
            serde_json::Deserializer::from_str(raw.get())
                .deserialize_map(BackupFields(ACCOUNT_FIELDS))
        } else {
            // Non-object account rows retain their individual validation outcome.
            serde_json::from_str(raw.get())
        }
        .map_err(D::Error::custom)?;
        Ok(Self(value))
    }
}

impl Bundle<BackupProxy, BackupAccount> {
    pub(crate) fn into_account_bundle(self) -> (Bundle, Option<Vec<Proxy>>) {
        let previous = self
            .proxies
            .iter()
            .any(|row| row.previous.is_some())
            .then(|| {
                self.proxies
                    .iter()
                    .map(|row| row.previous.as_ref().unwrap_or(&row.current).clone())
                    .collect()
            });
        let data = Bundle {
            kind: self.kind,
            version: self.version,
            exported_at: self.exported_at,
            proxies: self.proxies.into_iter().map(|row| row.current).collect(),
            accounts: self.accounts.into_iter().map(|row| row.0).collect(),
            skipped_shadows: self.skipped_shadows,
        };
        (data, previous)
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Proxy {
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(deserialize_with = "null_default")]
    pub protocol: String,
    #[serde(deserialize_with = "null_default")]
    pub host: String,
    #[serde(deserialize_with = "null_default")]
    pub port: i64,
    #[serde(deserialize_with = "null_default")]
    pub username: String,
    #[serde(deserialize_with = "null_default")]
    pub password: String,
    #[serde(deserialize_with = "null_default")]
    pub status: String,
    pub expires_at: Option<i64>,
    #[serde(deserialize_with = "null_default")]
    pub fallback_mode: String,
    #[serde(deserialize_with = "null_default")]
    pub backup_proxy_name: String,
    #[serde(deserialize_with = "null_default")]
    pub expiry_warn_days: i64,
    #[serde(deserialize_with = "null_default")]
    pub proxy_key: String,
    #[serde(skip)]
    pub source_backup: Option<super::SourceBackup>,
}
impl Proxy {
    pub fn status(&self) -> std::result::Result<Option<&'static str>, &'static str> {
        Self::normalize_status(&self.status)
    }
    pub(crate) fn normalize_status(
        status: &str,
    ) -> std::result::Result<Option<&'static str>, &'static str> {
        match status.trim().to_ascii_lowercase().as_str() {
            "" if status.is_empty() => Ok(None),
            "active" => Ok(Some("active")),
            "expired" | "disabled" | "inactive" => Ok(Some("inactive")),
            _ => Err("proxy status is invalid"),
        }
    }
    // The legacy batch handler skips the HTTP item validators. Ent and PG still
    // enforce byte lengths, nonempty required fields, int4, and text without NUL.
    pub(super) fn fits_storage(&self) -> bool {
        (1..=100).contains(&self.name.len())
            && (1..=20).contains(&self.protocol.len())
            && (1..=255).contains(&self.host.len())
            && self.username.len() <= 100
            && self.password.len() <= 100
            && i32::try_from(self.port).is_ok()
            && [
                &self.name,
                &self.protocol,
                &self.host,
                &self.username,
                &self.password,
            ]
            .into_iter()
            .all(|s| !s.contains('\0'))
    }
    pub fn check(&self) -> std::result::Result<(), &'static str> {
        if self.protocol.trim().is_empty() {
            return Err("proxy protocol is required");
        }
        if self.host.trim().is_empty() {
            return Err("proxy host is required");
        }
        if !(1..=65535).contains(&self.port) {
            return Err("proxy port is invalid");
        }
        if !matches!(
            self.protocol.as_str(),
            "http" | "https" | "socks5" | "socks5h"
        ) {
            return Err("proxy protocol is invalid");
        }
        self.status()?;
        Ok(())
    }
}
#[derive(Default, Deserialize, Serialize)]
pub(crate) struct Outcome {
    pub proxy_created: usize,
    pub proxy_reused: usize,
    pub proxy_failed: usize,
    pub account_created: usize,
    pub account_failed: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<Value>,
}
impl Outcome {
    pub fn note(&mut self, index: usize, message: &'static str) {
        self.errors.push(
            serde_json::json!({"kind":"proxy","name":format!("#{}",index+1),"message":message}),
        );
    }
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct ListQuery {
    pub protocol: String,
    pub status: String,
    pub search: String,
    pub sort_by: String,
    pub sort_order: String,
    pub page: String,
    pub page_size: String,
    pub limit: String,
}
