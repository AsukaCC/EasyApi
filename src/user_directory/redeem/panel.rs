use super::{
    AdminCredential, Error, Filter, ListParams, Result, Row, ScopedPermission, Store, amount, id,
    now, read, success,
};
use axum::{
    Json,
    extract::{Path, RawQuery, State, rejection::JsonRejection},
    http::header,
    response::{IntoResponse, Response},
};
use chrono::DateTime;
use chrono_tz::Tz;
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Sqlite, Transaction};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

pub(super) async fn write(
    store: &Store,
    actor: &AdminCredential,
) -> Result<Transaction<'static, Sqlite>> {
    let mut tx = store.0.begin_with("BEGIN IMMEDIATE").await?;
    let key = actor
        .actor_on(&mut tx, ScopedPermission::FullAccess)
        .await?;
    if !crate::admin_compliance::accepted_on(&mut tx, &key).await? {
        return Err(Error::Compliance);
    }
    Ok(tx)
}
pub(super) async fn expire(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response> {
    let mut tx = write(&store, &actor).await?;
    let row: Row =
        sqlx::query_as("UPDATE redeem_codes SET status='expired' WHERE id=? RETURNING *")
            .bind(id(&raw)?)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::RedeemMissing)?;
    let value = row.admin_value(now())?;
    tx.commit().await?;
    Ok(success(value))
}
pub(super) async fn delete(
    State(store): State<Store>,
    actor: AdminCredential,
    Path(raw): Path<String>,
) -> Result<Response> {
    let mut tx = write(&store, &actor).await?;
    sqlx::query("DELETE FROM redeem_codes WHERE id=?")
        .bind(id(&raw)?)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(success(
        json!({"message":"Redeem code deleted successfully"}),
    ))
}

#[derive(Deserialize)]
pub(super) struct Batch {
    ids: Vec<String>,
}
pub(super) async fn batch_delete(
    State(store): State<Store>,
    actor: AdminCredential,
    body: std::result::Result<Json<Batch>, JsonRejection>,
) -> Result<Response> {
    let mut tx = write(&store, &actor).await?;
    let Json(form) =
        body.map_err(|_| Error::Protected("", "Invalid request: invalid redeem code IDs"))?;
    if form.ids.is_empty() {
        return Err(Error::Protected(
            "",
            "Invalid request: at least one redeem code ID is required",
        ));
    }
    // The original counts each successful DELETE, even when a valid ID is
    // repeated or no longer exists. A non-UUID cannot match a PostgreSQL UUID.
    let ids: Vec<_> = form
        .ids
        .iter()
        .filter_map(|x| uuid::Uuid::parse_str(x).ok().map(|v| v.to_string()))
        .collect();
    sqlx::query("DELETE FROM redeem_codes WHERE id IN (SELECT value FROM json_each(?))")
        .bind(json!(ids).to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(success(
        json!({"deleted":ids.len(),"message":"Redeem codes deleted successfully"}),
    ))
}

fn format_date(us: i64, zone: Tz) -> Result<String> {
    let t = DateTime::from_timestamp_micros(us).ok_or(Error::Data)?;
    Ok(t.with_timezone(&zone)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string())
}

fn write_field(out: &mut String, field: &str) {
    // Match encoding/csv, including whitespace at the start and PostgreSQL's
    // end-of-data marker, which a reader must see as a literal field.
    if field.contains([',', '"', '\n', '\r'])
        || field.starts_with(char::is_whitespace)
        || field == "\\."
    {
        out.push('"');
        for c in field.chars() {
            if c == '"' {
                out.push('"');
            }
            out.push(c);
        }
        out.push('"');
    } else {
        out.push_str(field);
    }
}

pub(super) async fn export(
    State(store): State<Store>,
    actor: AdminCredential,
    RawQuery(raw): RawQuery,
    zone: Tz,
) -> Result<Response> {
    let mut tx = read(&store, &actor).await?;
    let p = ListParams::parse(raw.as_deref().unwrap_or(""));
    let filter = Filter::new(&p);
    let mut query = filter.records();
    let mut rows = query.build_query_as::<Row>().fetch(&mut *tx);
    let mut csv = "id,code,type,value,status,used_by,used_by_email,used_at,expires_at,created_at\n"
        .to_owned();
    const CHUNK: usize = 64 * 1024;
    let mut spill: Option<tokio::fs::File> = None;
    while let Some(row) = rows.try_next().await? {
        // JSON uses a typed timezone-aware date and the effective status.
        // The source export instead shows the stored status and local wall time.
        let value = amount(&row.value)?.number().as_f64().ok_or(Error::Data)?;
        let formatted = format!("{value:.2}");
        let date = |v: Option<i64>| {
            v.map(|n| format_date(n, zone))
                .transpose()
                .map(Option::unwrap_or_default)
        };
        let (used, expires, created) = (
            date(row.used_us)?,
            date(row.expires_us)?,
            format_date(row.created_us, zone)?,
        );
        for (idx, field) in [
            row.id.as_str(),
            &row.code,
            &row.kind,
            &formatted,
            &row.status,
            row.used_by.as_deref().unwrap_or(""),
            row.email.as_deref().unwrap_or(""),
            &used,
            &expires,
            &created,
        ]
        .into_iter()
        .enumerate()
        {
            if idx != 0 {
                csv.push(',');
            }
            write_field(&mut csv, field);
        }
        csv.push('\n');
        if csv.len() >= CHUNK {
            let file = match &mut spill {
                Some(file) => file,
                None => {
                    let file = tokio::task::spawn_blocking(tempfile::tempfile)
                        .await
                        .map_err(|_| Error::Data)?
                        .map_err(|_| Error::Data)?;
                    spill.insert(tokio::fs::File::from_std(file))
                }
            };
            file.write_all(csv.as_bytes())
                .await
                .map_err(|_| Error::Data)?;
            csv.clear();
        }
    }
    drop(rows);
    tx.commit().await?;
    let body = if let Some(mut file) = spill {
        file.write_all(csv.as_bytes())
            .await
            .map_err(|_| Error::Data)?;
        file.flush().await.map_err(|_| Error::Data)?;
        file.rewind().await.map_err(|_| Error::Data)?;
        axum::body::Body::from_stream(futures_util::stream::try_unfold(
            file,
            |mut file| async move {
                let mut chunk = vec![0; CHUNK];
                let len = file.read(&mut chunk).await?;
                chunk.truncate(len);
                Ok::<_, std::io::Error>((len != 0).then_some((chunk, file)))
            },
        ))
    } else {
        axum::body::Body::from(csv)
    };
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=redeem_codes.csv",
            ),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        body,
    )
        .into_response())
}
