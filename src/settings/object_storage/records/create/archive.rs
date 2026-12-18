use super::super::{Part, s3};
use super::{Record, S3, Store, save};
use axum::http::Method;
use flate2::{Compression, write::GzEncoder};
use futures_util::TryStreamExt;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::PathBuf,
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

const PART_BYTES: u64 = 4 * 1024 * 1024 * 1024;

struct Archive {
    file: File,
    bytes: i64,
    parts: Vec<Part>,
}

fn compress(
    live: PathBuf,
    fingerprint: [u8; 32],
    part_root: &str,
    id: &str,
) -> anyhow::Result<Archive> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let temporary = builder.prefix("easyapi-backup-").tempdir()?;
    let path = temporary.path().join("snapshot");
    crate::backup::copy_snapshot(live, path.clone(), &fingerprint, false, Some(id))?;
    let mut snapshot = File::open(path)?;
    // The snapshot is now accessible exclusively through this descriptor.
    temporary.close()?;
    let mut gz = GzEncoder::new(tempfile::tempfile()?, Compression::default());
    io::copy(&mut snapshot, &mut gz)?;
    drop(snapshot);
    let mut file = gz.finish()?;
    let len = file.metadata()?.len();
    let mut parts = Vec::new();
    if len > PART_BYTES {
        file.rewind()?;
        let mut remaining = len;
        while remaining > 0 {
            let bytes = remaining.min(PART_BYTES);
            let mut hash = Sha256::new();
            let count = io::copy(&mut (&mut file).take(bytes), &mut hash)?;
            anyhow::ensure!(count == bytes, "incomplete gzip archive");
            let index = i64::try_from(parts.len() + 1)?;
            parts.push(Part {
                index,
                s3_key: format!("{part_root}/payload.part-{index:06}"),
                size_bytes: bytes.try_into()?,
                sha256: hex::encode(hash.finalize()),
            });
            remaining -= bytes;
        }
    }
    Ok(Archive {
        file,
        bytes: len.try_into()?,
        parts,
    })
}

pub(super) async fn execute(
    store: &Store,
    cfg: &S3,
    record: &mut Record,
    root: &str,
) -> Result<(), &'static str> {
    record.progress = "dumping".into();
    save(store, record)
        .await
        .map_err(|_| "could not save backup progress")?;
    let live = store.0.connect_options().get_filename().to_owned();
    let fingerprint = store.1.fingerprint;
    let part_root = format!("{root}/{}", record.id);
    let id = record.id.clone();
    let archive = tokio::task::spawn_blocking(move || compress(live, fingerprint, &part_root, &id))
        .await
        .map_err(|_| "snapshot worker interrupted")?
        .map_err(|_| "could not create verified SQLite archive")?;
    record.size_bytes = archive.bytes;
    record.parts = archive.parts;
    if !record.parts.is_empty() {
        record.s3_key.clear();
    }
    record.progress = "uploading".into();
    save(store, record)
        .await
        .map_err(|_| "could not save upload plan")?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "could not create S3 upload client")?;
    let mut file = tokio::fs::File::from_std(archive.file);
    file.seek(SeekFrom::Start(0))
        .await
        .map_err(|_| "could not read archive")?;
    if record.parts.is_empty() {
        upload(
            &client,
            cfg,
            &file,
            &record.s3_key,
            archive.bytes,
            "application/gzip",
        )
        .await?;
    } else {
        for part in &record.parts {
            upload(
                &client,
                cfg,
                &file,
                &part.s3_key,
                part.size_bytes,
                "application/octet-stream",
            )
            .await?;
        }
    }
    Ok(())
}

async fn upload(
    client: &reqwest::Client,
    cfg: &S3,
    file: &tokio::fs::File,
    key: &str,
    bytes: i64,
    mime: &str,
) -> Result<(), &'static str> {
    let url = s3::address(cfg, &cfg.region, Some(key)).map_err(|_| "invalid S3 object address")?;
    let headers = s3::signed(cfg, &cfg.region, &url, &Method::PUT, Some(mime))
        .map_err(|_| "could not sign S3 upload")?;
    let reader = file
        .try_clone()
        .await
        .map_err(|_| "could not read backup archive")?
        .take(bytes as u64);
    let body = reqwest::Body::wrap(http_body_util::StreamBody::new(
        ReaderStream::new(reader).map_ok(http_body::Frame::data),
    ));
    let response = client
        .put(url)
        .headers(headers)
        .header(reqwest::header::CONTENT_LENGTH, bytes)
        .body(body)
        .send()
        .await
        .map_err(|_| "S3 backup upload failed")?;
    if !response.status().is_success() {
        return Err("S3 rejected backup upload");
    }
    Ok(())
}
