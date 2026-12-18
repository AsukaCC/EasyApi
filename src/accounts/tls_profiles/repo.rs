use super::{Error, Input, Result};
use chrono::{DateTime, SecondsFormat};
use serde_json::Value;
use sqlx::SqliteConnection;

const INTERNAL: Error = Error::ProxyFailure(
    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
    "",
    "internal error",
);

fn validate_name_length(name: &str) -> Result<()> {
    if name.len() > 100 {
        return Err(INTERNAL);
    }
    Ok(())
}

fn write_error(error: sqlx::Error) -> Error {
    if error
        .as_database_error()
        .is_some_and(|e| e.is_unique_violation() || e.is_check_violation())
    {
        INTERNAL
    } else {
        Error::from(error)
    }
}

#[derive(sqlx::FromRow)]
struct Stored {
    id: String,
    document: String,
    created_us: i64,
    updated_us: i64,
}

impl Stored {
    fn response(self) -> Result<Value> {
        let timestamp = |us| {
            DateTime::from_timestamp_micros(us)
                .map(|t| t.to_rfc3339_opts(SecondsFormat::AutoSi, true))
                .ok_or(Error::Storage)
        };
        let mut value: Value = serde_json::from_str(&self.document).map_err(|_| Error::Storage)?;
        value["id"] = self.id.into();
        value["created_at"] = timestamp(self.created_us)?.into();
        value["updated_at"] = timestamp(self.updated_us)?.into();
        Ok(value)
    }
}

pub(super) async fn list(db: &mut SqliteConnection) -> Result<Vec<Value>> {
    let rows: Vec<Stored> = sqlx::query_as("SELECT id,document,created_us,updated_us FROM tls_fingerprint_profile_documents ORDER BY name")
        .fetch_all(db).await?;
    rows.into_iter().map(Stored::response).collect()
}

pub(super) async fn get(db: &mut SqliteConnection, id: &str) -> Result<Value> {
    sqlx::query_as::<_,Stored>("SELECT id,document,created_us,updated_us FROM tls_fingerprint_profile_documents WHERE id=?")
        .bind(id).fetch_optional(db).await?.ok_or(super::MISSING)?.response()
}

pub(super) async fn save(
    db: &mut SqliteConnection,
    id: Option<&str>,
    input: Input,
) -> Result<Value> {
    let now = DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros();
    let new_id;
    let id = match id {
        None => {
            let name = input
                .name
                .as_deref()
                .filter(|n| !n.is_empty())
                .ok_or(Error::Bad("name is required"))?;
            validate_name_length(name)?;
            new_id = uuid::Uuid::now_v7().to_string();
            sqlx::query("INSERT INTO tls_fingerprint_profiles(id,name,created_us,updated_us) VALUES(?,?,?,?)")
                .bind(&new_id).bind(name).bind(now).bind(now).execute(&mut *db).await.map_err(write_error)?;
            &new_id
        }
        Some(id) => {
            if !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM tls_fingerprint_profiles WHERE id=?)",
            )
            .bind(id)
            .fetch_one(&mut *db)
            .await?
            {
                return Err(super::MISSING);
            }
            if input.name.as_deref() == Some("") {
                return Err(Error::Bad("name: name is required"));
            }
            if let Some(name) = &input.name {
                validate_name_length(name)?;
            }
            id
        }
    };
    // A null or omitted property keeps its prior value. An explicit empty array clears it.
    let patch = serde_json::to_string(&input).map_err(|_| Error::Storage)?;
    sqlx::query("UPDATE tls_fingerprint_profiles SET name=coalesce(?1->>'name',name),
        description=coalesce(?1->>'description',description),enable_grease=coalesce(?1->>'enable_grease',enable_grease),
        cipher_suites=coalesce(?1->>'cipher_suites',cipher_suites), curves=coalesce(?1->>'curves',curves),
        point_formats=coalesce(?1->>'point_formats',point_formats), signature_algorithms=coalesce(?1->>'signature_algorithms',signature_algorithms),
        alpn_protocols=coalesce(?1->>'alpn_protocols',alpn_protocols), supported_versions=coalesce(?1->>'supported_versions',supported_versions),
        key_share_groups=coalesce(?1->>'key_share_groups',key_share_groups), psk_modes=coalesce(?1->>'psk_modes',psk_modes),
        extensions=coalesce(?1->>'extensions',extensions), updated_us=?2 WHERE id=?3")
        .bind(patch).bind(now).bind(id).execute(&mut *db).await.map_err(write_error)?;
    get(db, id).await
}

pub(super) async fn delete(db: &mut SqliteConnection, id: &str) -> Result<()> {
    let deleted = sqlx::query("DELETE FROM tls_fingerprint_profiles WHERE id=?")
        .bind(id)
        .execute(db)
        .await?;
    // The original DeleteOneID repository propagates a missing row as an untyped storage error.
    if deleted.rows_affected() != 1 {
        return Err(INTERNAL);
    }
    Ok(())
}
