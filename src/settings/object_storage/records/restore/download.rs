use super::super::s3;
use super::{Record, S3};
use axum::http::Method;
use sha2::{Digest, Sha256};
use std::{fs::File, time::Duration};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

pub(super) async fn archive(cfg: &S3, record: &Record) -> Result<File, &'static str> {
    let mut parts: Vec<_> = record.parts.iter().collect();
    parts.sort_by_key(|p| p.index);
    let mut total = 0_i64;
    for (n, part) in parts.iter().enumerate() {
        if part.index != n as i64 + 1
            || part.s3_key.is_empty()
            || part.size_bytes <= 0
            || (!part.sha256.is_empty()
                && (part.sha256.len() != 64 || !part.sha256.bytes().all(|b| b.is_ascii_hexdigit())))
        {
            return Err("invalid backup part metadata");
        }
        total = total
            .checked_add(part.size_bytes)
            .ok_or("backup archive size overflow")?;
    }
    if record.parts.is_empty() && record.s3_key.is_empty() {
        return Err("missing backup object");
    }
    if !record.parts.is_empty() && record.size_bytes > 0 && total != record.size_bytes {
        return Err("backup archive size mismatch");
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "could not create S3 client")?;
    let mut out = tokio::fs::File::from_std(
        tempfile::tempfile().map_err(|_| "could not create private archive")?,
    );
    if record.parts.is_empty() {
        object(
            &client,
            cfg,
            &mut out,
            &record.s3_key,
            record.size_bytes,
            "",
        )
        .await?;
    } else {
        for p in parts {
            object(&client, cfg, &mut out, &p.s3_key, p.size_bytes, &p.sha256).await?;
        }
    }
    out.flush().await.map_err(|_| "could not finish archive")?;
    out.rewind().await.map_err(|_| "could not rewind archive")?;
    Ok(out.into_std().await)
}

async fn object(
    client: &reqwest::Client,
    cfg: &S3,
    file: &mut tokio::fs::File,
    key: &str,
    size: i64,
    expected: &str,
) -> Result<(), &'static str> {
    let url =
        s3::address(cfg, &cfg.region, Some(key)).map_err(|_| "invalid backup object address")?;
    let mut response = s3::send(client, cfg, &cfg.region, &url, Method::GET, None)
        .await
        .map_err(|_| "S3 backup download failed")?;
    let mut written = 0_i64;
    let mut digest = Sha256::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "incomplete S3 download")?
    {
        written = written
            .checked_add(chunk.len() as i64)
            .ok_or("backup size overflow")?;
        if size > 0 && written > size {
            return Err("backup object exceeds recorded length");
        }
        if !expected.is_empty() {
            digest.update(&chunk);
        }
        file.write_all(&chunk)
            .await
            .map_err(|_| "could not stage backup archive")?;
    }
    if written == 0 || (size > 0 && written != size) {
        return Err("backup object size mismatch");
    }
    if !expected.is_empty() && !expected.eq_ignore_ascii_case(&hex::encode(digest.finalize())) {
        return Err("backup part checksum mismatch");
    }
    Ok(())
}
