//! Go binds and validates these request bodies before checking the retired agent.
use super::{Action, Fault};
use serde_json::{Map, Value};
type Fields = Map<String, Value>;
const STORE_TEXT: &[&str] = &[
    "endpoint",
    "region",
    "bucket",
    "access_key_id",
    "secret_access_key",
    "prefix",
];
const STORE_FLAGS: &[&str] = &["force_path_style", "use_ssl"];
const PG_TEXT: &[&str] = &[
    "host",
    "user",
    "password",
    "database",
    "ssl_mode",
    "container_name",
];
const REDIS_TEXT: &[&str] = &["addr", "username", "password", "container_name"];

fn lookup<'a>(fields: &'a Fields, name: &str) -> Option<&'a Value> {
    fields
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
        .filter(|v| !v.is_null())
}
fn check(fields: &Fields, names: &[&str], expected: &str) -> Result<(), Fault> {
    for name in names {
        if let Some(value) = lookup(fields, name) {
            let valid = match expected {
                "string" => value.is_string(),
                "bool" => value.is_boolean(),
                "int32" => value.as_i64().and_then(|n| i32::try_from(n).ok()).is_some(),
                _ => false,
            };
            if !valid {
                return Err(Fault::JsonBinding(format!(
                    "invalid {expected} field {name}"
                )));
            }
        }
    }
    Ok(())
}
fn nested(
    fields: &Fields,
    name: &str,
    f: impl FnOnce(&Fields) -> Result<(), Fault>,
) -> Result<(), Fault> {
    if let Some(value) = lookup(fields, name) {
        f(value
            .as_object()
            .ok_or_else(|| Fault::JsonBinding(format!("invalid object field {name}")))?)?;
    }
    Ok(())
}
fn storage(fields: &Fields) -> Result<(), Fault> {
    check(fields, STORE_TEXT, "string")?;
    check(fields, STORE_FLAGS, "bool")
}
fn config(fields: &Fields) -> Result<(), Fault> {
    check(
        fields,
        &[
            "source_mode",
            "backup_root",
            "sqlite_path",
            "active_postgres_profile_id",
            "active_redis_profile_id",
            "active_s3_profile_id",
        ],
        "string",
    )?;
    check(fields, &["retention_days", "keep_last"], "int32")?;
    nested(fields, "postgres", |p| {
        check(p, PG_TEXT, "string")?;
        check(p, &["password_configured"], "bool")?;
        check(p, &["port"], "int32")
    })?;
    nested(fields, "redis", |r| {
        check(r, REDIS_TEXT, "string")?;
        check(r, &["password_configured"], "bool")?;
        check(r, &["db"], "int32")
    })?;
    nested(fields, "s3", |s| {
        storage(s)?;
        check(s, &["enabled", "secret_access_key_configured"], "bool")
    })
}
fn required(fields: &Fields, request: &str, props: &[(&str, &str)]) -> Result<(), Fault> {
    let mut errors = Vec::new();
    for (json, go) in props {
        if lookup(fields, json)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .is_empty()
        {
            errors.push(format!("Key: '{request}.{go}' Error:Field validation for '{go}' failed on the 'required' tag"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(Fault::JsonBinding(errors.join("\n")))
    }
}
pub(super) fn validate(op: Action, body: &[u8]) -> Result<(), Fault> {
    use Action::*;
    let value = serde_json::Deserializer::from_slice(body)
        .into_iter::<Value>()
        .next()
        .transpose()
        .map_err(|_| Fault::Bad("Invalid request: invalid JSON"))?
        .unwrap_or(Value::Null);
    if body.iter().all(u8::is_ascii_whitespace) {
        return Err(Fault::Bad("Invalid request: EOF"));
    }
    let empty = Fields::new();
    let fields = if value.is_null() {
        &empty
    } else {
        value
            .as_object()
            .ok_or(Fault::Bad("Invalid request: expected JSON object"))?
    };
    match op {
        Config => config(fields),
        TestS3 => {
            storage(fields)?;
            required(
                fields,
                "TestS3ConnectionRequest",
                &[("region", "Region"), ("bucket", "Bucket")],
            )
        }
        CreateJob => {
            check(
                fields,
                &[
                    "backup_type",
                    "s3_profile_id",
                    "postgres_profile_id",
                    "redis_profile_id",
                    "idempotency_key",
                ],
                "string",
            )?;
            check(fields, &["upload_to_s3"], "bool")?;
            required(
                fields,
                "CreateBackupJobRequest",
                &[("backup_type", "BackupType")],
            )?;
            if !matches!(
                lookup(fields, "backup_type").and_then(Value::as_str),
                Some("postgres" | "redis" | "full")
            ) {
                return Err(Fault::JsonBinding("Key: 'CreateBackupJobRequest.BackupType' Error:Field validation for 'BackupType' failed on the 'oneof' tag".into()));
            }
            Ok(())
        }
        CreateSource | UpdateSource | CreateS3 | UpdateS3 => {
            check(fields, &["name"], "string")?;
            let create = matches!(op, CreateSource | CreateS3);
            if create {
                check(fields, &["profile_id"], "string")?;
                check(fields, &["set_active"], "bool")?;
            }
            if matches!(op, CreateSource | UpdateSource) {
                nested(fields, "config", |p| {
                    check(p, PG_TEXT, "string")?;
                    check(p, REDIS_TEXT, "string")?;
                    check(p, &["port", "db"], "int32")
                })?;
            } else {
                storage(fields)?;
                check(fields, &["enabled"], "bool")?;
            }
            let request = match op {
                CreateSource => "CreateSourceProfileRequest",
                UpdateSource => "UpdateSourceProfileRequest",
                CreateS3 => "CreateS3ProfileRequest",
                _ => "UpdateS3ProfileRequest",
            };
            if create {
                required(
                    fields,
                    request,
                    &[("profile_id", "ProfileID"), ("name", "Name")],
                )
            } else {
                required(fields, request, &[("name", "Name")])
            }
        }
        _ => Ok(()),
    }
}
