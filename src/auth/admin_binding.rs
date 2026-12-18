//! Administrative repairs share ownership indexes with the sign-in paths.
mod channel;
mod identity;
#[cfg(feature = "legacy-postgres")]
mod legacy;

use super::connect_identity::Provider;
use crate::{Store, user_directory::Error};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::SqliteConnection;

type Result<T> = std::result::Result<T, Error>;
type Metadata = Map<String, Value>;

fn null_string<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<String, D::Error> {
    Ok(Option::<String>::deserialize(input)?.unwrap_or_default())
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Input {
    #[serde(deserialize_with = "null_string")]
    provider_type: String,
    #[serde(deserialize_with = "null_string")]
    provider_key: String,
    #[serde(deserialize_with = "null_string")]
    provider_subject: String,
    issuer: Option<String>,
    metadata: Option<Metadata>,
    channel: Option<Channel>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Channel {
    #[serde(deserialize_with = "null_string")]
    channel: String,
    #[serde(deserialize_with = "null_string")]
    channel_app_id: String,
    #[serde(deserialize_with = "null_string")]
    channel_subject: String,
    metadata: Option<Metadata>,
}

#[derive(sqlx::FromRow)]
struct Record {
    id: String,
    owner: String,
    envelope: Option<Vec<u8>>,
    stamp: Option<String>,
    #[sqlx(default)]
    email_source: Option<String>,
}

struct Binding<'a> {
    store: &'a Store,
    user: &'a str,
    provider: &'a str,
    key: &'a str,
    subject: &'a str,
    now: String,
}

impl Binding<'_> {
    fn canonical_key(&self) -> &str {
        if self.provider == "wechat" && self.key.eq_ignore_ascii_case("wechat-main") {
            "wechat-main"
        } else {
            self.key
        }
    }

    fn wechat_aliases(&self) -> [Option<&str>; 2] {
        [
            (!self.key.eq_ignore_ascii_case("wechat-main")).then_some("wechat-main"),
            (!self.key.eq_ignore_ascii_case("wechat")).then_some("wechat"),
        ]
    }

    fn connect_provider(&self) -> Provider {
        match self.provider {
            "oidc" => Provider::Oidc,
            "dingtalk" => Provider::Dingtalk,
            _ => unreachable!("only connect providers have a connect index"),
        }
    }

    fn document(
        &self,
        kind: &str,
        record: Option<&Record>,
        fields: Value,
        metadata: Option<&Metadata>,
    ) -> Result<Value> {
        let id = record
            .map(|r| r.id.clone())
            .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
        let aad = format!("{}/{kind}/{id}", self.provider);
        let mut doc: Value = if let Some(blob) = record.and_then(|r| r.envelope.as_deref()) {
            let original: Value = serde_json::from_slice(&self.store.archive_open(&aad, blob)?)
                .map_err(|_| Error::Data)?;
            if original["id"] != id || original["provider_type"] != self.provider {
                return Err(Error::Data);
            }
            let same_key = original["provider_key"].as_str().is_some_and(|key| {
                key == self.key
                    || (self.provider == "wechat" && self.wechat_aliases().contains(&Some(key)))
            });
            let same_tuple = match kind {
                "identity" => {
                    original["user_id"] == self.user && original["provider_subject"] == self.subject
                }
                "channel" => ["channel", "channel_app_id", "channel_subject"]
                    .iter()
                    .all(|key| original[key] == fields[key]),
                _ => false,
            };
            if !same_key || !same_tuple {
                return Err(Error::Data);
            }
            original
        } else {
            json!({})
        };
        let obj = doc.as_object_mut().ok_or(Error::Data)?;
        obj.extend(fields.as_object().ok_or(Error::Data)?.clone());
        obj.entry("created_at").or_insert_with(|| {
            // Earlier native WeChat records only persisted their UUIDv7 creation clock.
            let native_time = record
                .and_then(|r| uuid::Uuid::parse_str(&r.id).ok())
                .filter(|uuid| uuid.get_version_num() == 7)
                .and_then(|uuid| uuid.get_timestamp())
                .and_then(|t| {
                    let (seconds, nanos) = t.to_unix();
                    chrono::DateTime::from_timestamp(i64::try_from(seconds).ok()?, nanos)
                });
            if let Some(stamp) = record.and_then(|r| r.stamp.as_deref()) {
                json!(stamp)
            } else if let Some(time) = native_time {
                json!(time)
            } else {
                json!(self.now)
            }
        });
        obj.insert("id".into(), id.into());
        obj.insert("provider_type".into(), self.provider.into());
        obj.insert("provider_key".into(), self.canonical_key().into());
        if let Some(meta) = metadata {
            obj.insert("metadata".into(), Value::Object(meta.clone()));
        } else {
            obj.entry("metadata").or_insert_with(|| {
                match record.and_then(|r| r.email_source.as_deref()) {
                    Some(
                        source @ ("auth_service_dual_write"
                        | "auth_service_login_backfill"
                        | "auth_service_email_bind"),
                    ) => json!({"source":source}),
                    _ => json!({}),
                }
            });
        }
        obj.insert("updated_at".into(), self.now.clone().into());
        Ok(doc)
    }

    fn seal(&self, kind: &str, doc: &Value) -> Result<Vec<u8>> {
        let id = doc["id"].as_str().ok_or(Error::Data)?;
        let raw = serde_json::to_vec(doc).map_err(|_| Error::Data)?;
        Ok(self
            .store
            .archive_seal(&format!("{}/{kind}/{id}", self.provider), &raw)?)
    }
}

fn invalid(message: &'static str) -> Error {
    Error::Protected("INVALID_INPUT", message)
}

pub(crate) async fn bind(
    store: &Store,
    db: &mut SqliteConnection,
    user: &str,
    input: Input,
) -> Result<Value> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND deleted_at IS NULL)")
            .bind(user)
            .fetch_one(&mut *db)
            .await?;
    if !exists {
        return Err(Error::NotFound);
    }
    let provider = input.provider_type.trim().to_ascii_lowercase();
    if !matches!(provider.as_str(), "email" | "oidc" | "dingtalk" | "wechat") {
        return Err(invalid(
            "provider_type must be one of email, oidc, wechat, or dingtalk",
        ));
    }
    let binding = Binding {
        store,
        user,
        provider: &provider,
        key: input.provider_key.trim(),
        subject: input.provider_subject.trim(),
        now: chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
            .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
    };
    if binding.key.is_empty() || binding.subject.is_empty() {
        return Err(invalid(
            "provider_type, provider_key, and provider_subject are required",
        ));
    }
    if let Some(c) = &input.channel
        && [
            c.channel.trim(),
            c.channel_app_id.trim(),
            c.channel_subject.trim(),
        ]
        .contains(&"")
    {
        return Err(invalid(
            "channel, channel_app_id, and channel_subject are required when channel binding is provided",
        ));
    }
    // Earlier candidates already have complete provider-specific indexes. Only a repair
    // that needs the extra source documents or channels depends on the 0382 inventory.
    let manifest = match (provider.as_str(), input.channel.is_some()) {
        ("wechat", _) => "legacy_wechat_identity_manifest",
        ("oidc", false) => "legacy_oidc_identity_manifest",
        ("dingtalk", false) => "legacy_dingtalk_identity_manifest",
        _ => "legacy_admin_identity_manifest",
    };
    let ready: bool = sqlx::query_scalar(&format!(
        "SELECT EXISTS(SELECT 1 FROM installation WHERE native_dispatch=1 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest))
         OR EXISTS(SELECT 1 FROM {manifest} JOIN legacy_usage_manifest USING(source_id,singleton))"))
        .fetch_one(&mut *db).await?;
    if !ready {
        return Err(super::Error::Unavailable.into());
    }
    let mut doc = binding
        .write_identity(db, input.issuer.as_deref(), input.metadata.as_ref())
        .await?;
    let obj = doc.as_object_mut().ok_or(Error::Data)?;
    let id = obj.remove("id").ok_or(Error::Data)?;
    // The client contract exposes only these fields, even for richer migrated documents.
    obj.retain(|key, value| {
        matches!(
            key.as_str(),
            "user_id"
                | "provider_type"
                | "provider_key"
                | "provider_subject"
                | "verified_at"
                | "metadata"
                | "created_at"
                | "updated_at"
        ) || key == "issuer" && !value.is_null()
    });
    if let Some(c) = input.channel {
        obj.insert(
            "channel".into(),
            binding
                .write_channel(db, id.as_str().ok_or(Error::Data)?, c)
                .await?,
        );
    }
    Ok(doc)
}
