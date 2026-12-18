//! Stage a release in a private directory on the executable's filesystem.
use super::github::{Asset, REPOSITORY, ReleaseInfo};
use crate::Store;
use anyhow::{Context, Result, anyhow, bail, ensure};
use flate2::read::MultiGzDecoder;
use reqwest::{Client, Url};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek},
    path::{Component, Path},
    time::Duration,
};
use tokio::io::AsyncWriteExt;

const MAX_SIZE: u64 = 500 * 1024 * 1024;
const MAX_CHECKSUMS: u64 = 1024 * 1024;

fn platform() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "386",
        arch => arch,
    };
    format!("{os}_{arch}")
}

fn select(info: &ReleaseInfo) -> Result<(&Asset, Option<&Asset>)> {
    let platform = platform();
    let mut packages = info.assets.iter().filter(|asset| {
        let name = asset.name.as_str();
        let stem = [".tar.gz", ".tgz", ".tar", ".gz", ".exe"]
            .iter()
            .find_map(|ext| name.strip_suffix(ext))
            .unwrap_or(name);
        stem == platform
            || stem.ends_with(&format!("_{platform}"))
            || stem.ends_with(&format!("-{platform}"))
    });
    let package = packages
        .next()
        .context("no compatible EasyApi release asset")?;
    ensure!(
        packages.next().is_none(),
        "ambiguous EasyApi release assets"
    );
    let mut sums = info.assets.iter().filter(|a| a.name == "checksums.txt");
    let checksums = sums.next();
    ensure!(sums.next().is_none(), "ambiguous release checksum files");
    Ok((package, checksums))
}

fn secure(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

fn asset_url(asset: &Asset) -> Result<Url> {
    let url = Url::parse(&asset.download_url).map_err(|_| anyhow!("invalid release asset URL"))?;
    let mut segments = url.path_segments().context("invalid release asset path")?;
    let (owner, repo) = REPOSITORY.split_once('/').expect("fixed GitHub repository");
    ensure!(
        secure(&url)
            && url.host_str() == Some("github.com")
            && segments.next() == Some(owner)
            && segments.next() == Some(repo)
            && segments.next() == Some("releases")
            && segments.next() == Some("download")
            && segments.next().is_some_and(|s| !s.is_empty())
            && segments.next() == Some(asset.name.as_str())
            && segments.next().is_none(),
        "invalid release asset location"
    );
    Ok(url)
}

fn client(store: &Store) -> Result<Client> {
    let builder = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15 * 60))
        .user_agent(concat!("EasyApi-Updater/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::custom(|hop| {
            let url = hop.url();
            if hop.previous().len() < 10
                && secure(url)
                && matches!(
                    url.host_str(),
                    Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
                )
            {
                hop.follow()
            } else {
                hop.stop()
            }
        }));
    store
        .8
        .pricing
        .update_proxy(builder)
        .map_err(|s| anyhow!(s))?
        .build()
        .map_err(|_| anyhow!("could not initialize release download"))
}

async fn download(
    client: &Client,
    asset: &Asset,
    out: &mut tokio::fs::File,
    limit: u64,
) -> Result<String> {
    let url = asset_url(asset)?;
    let request = match (asset.id, std::env::var("UPDATE_GITHUB_TOKEN")) {
        (Some(id), Ok(token)) if !token.is_empty() => client
            .get(format!(
                "https://api.github.com/repos/{REPOSITORY}/releases/assets/{id}"
            ))
            .header(reqwest::header::ACCEPT, "application/octet-stream")
            .bearer_auth(token),
        _ => client.get(url),
    };
    let mut res = request
        .send()
        .await
        .map_err(|_| anyhow!("release download failed"))?;
    ensure!(
        res.status() == reqwest::StatusCode::OK,
        "release download returned HTTP {}",
        res.status().as_u16()
    );
    let expected = u64::try_from(asset.size).context("invalid release asset size")?;
    ensure!(
        expected <= limit && res.content_length().is_none_or(|n| n <= limit),
        "release asset too large"
    );
    let mut hash = Sha256::new();
    let mut total = 0u64;
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|_| anyhow!("incomplete release download"))?
    {
        total += chunk.len() as u64;
        ensure!(total <= limit, "release asset too large");
        out.write_all(&chunk).await?;
        hash.update(&chunk);
    }
    ensure!(
        total > 0 && (expected == 0 || expected == total),
        "incomplete release asset"
    );
    out.flush().await?;
    let digest = hex::encode(hash.finalize());
    if let Some(published) = asset.digest.as_deref().filter(|s| !s.is_empty()) {
        ensure!(
            published
                .strip_prefix("sha256:")
                .is_some_and(|s| s.eq_ignore_ascii_case(&digest)),
            "release asset digest mismatch"
        );
    }
    Ok(digest)
}

fn check_digest(text: &str, name: &str, digest: &str) -> Result<()> {
    let mut matches = text.lines().filter_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        let hash = fields.next()?;
        let file = fields.next()?.trim_start_matches('*');
        (file == name && fields.next().is_none()).then_some(hash)
    });
    ensure!(
        matches
            .next()
            .is_some_and(|h| h.eq_ignore_ascii_case(digest))
            && matches.next().is_none(),
        "release checksum missing, ambiguous or incorrect"
    );
    Ok(())
}

pub(super) async fn stage(store: &Store, info: &ReleaseInfo, dir: &Path) -> Result<()> {
    let (asset, checksums) = select(info)?;
    let client = client(store)?;
    let mut archive = tokio::fs::File::from_std(tempfile::tempfile_in(dir)?);
    let digest = download(&client, asset, &mut archive, MAX_SIZE).await?;
    if let Some(sums) = checksums {
        let mut file = tokio::fs::File::from_std(tempfile::tempfile_in(dir)?);
        download(&client, sums, &mut file, MAX_CHECKSUMS).await?;
        let mut file = file.into_std().await;
        file.rewind()?;
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        check_digest(&text, &asset.name, &digest)?;
    }
    let archive = archive.into_std().await;
    let name = asset.name.clone();
    let out = File::create_new(dir.join("next"))?;
    tokio::task::spawn_blocking(move || extract(archive, &name, out)).await??;
    Ok(())
}

fn extract(mut file: File, name: &str, mut out: File) -> Result<()> {
    file.rewind()?;
    let mut reader: Box<dyn Read> = if name.ends_with(".gz") || name.ends_with(".tgz") {
        Box::new(MultiGzDecoder::new(file))
    } else {
        Box::new(file)
    };
    let len = if name.ends_with(".tar") || name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        let mut input = tar::Archive::new(reader.take(2 * MAX_SIZE + 1));
        let mut len = None;
        for entry in input.entries()? {
            let mut entry = entry?;
            let path = entry.path()?;
            ensure!(
                path.components()
                    .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
                "invalid release archive path"
            );
            let binary = if cfg!(windows) {
                "easyapi.exe"
            } else {
                "easyapi"
            };
            if entry.header().entry_type().is_dir() {
                continue;
            }
            if path.file_name().is_some_and(|s| s == binary) {
                ensure!(
                    len.is_none()
                        && entry.header().entry_type().is_file()
                        && entry.size() <= MAX_SIZE,
                    "invalid release binary entry"
                );
                let expected = entry.size();
                let copied = io::copy(&mut entry, &mut out)?;
                ensure!(copied == expected, "truncated release binary");
                len = Some(copied);
            }
        }
        ensure!(input.into_inner().limit() > 0, "release archive too large");
        len.context("EasyApi binary missing from release archive")?
    } else {
        io::copy(&mut reader.by_ref().take(MAX_SIZE + 1), &mut out)?
    };
    if len == 0 || len > MAX_SIZE {
        bail!("invalid release binary size");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        out.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    out.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn checksum_must_match_the_selected_archive_once() {
        let name = "easyapi_0.2.0_linux_amd64.tar.gz";
        let digest = "1".repeat(64);
        let other = format!("{}  other.tar.gz\n", "0".repeat(64));
        let good = format!("{digest}  {name}\n");
        assert!(check_digest(&(other.clone() + &good), name, &digest).is_ok());
        assert!(check_digest(&other, name, &digest).is_err());
        assert!(check_digest(&(good.clone() + &good), name, &digest).is_err());
        assert!(check_digest(&good, name, &"2".repeat(64)).is_err());
    }

    #[test]
    fn extracts_the_binary_inside_a_directory_of_the_same_name() {
        let mut archive = tar::Builder::new(tempfile::tempfile().unwrap());
        let mut directory = tar::Header::new_gnu();
        directory.set_entry_type(tar::EntryType::Directory);
        directory.set_size(0);
        archive
            .append_data(&mut directory, "easyapi/", io::empty())
            .unwrap();
        let mut header = tar::Header::new_gnu();
        header.set_size(7);
        let name = if cfg!(windows) {
            "easyapi/easyapi.exe"
        } else {
            "easyapi/easyapi"
        };
        archive
            .append_data(&mut header, name, &b"fixture"[..])
            .unwrap();
        let mut file = archive.into_inner().unwrap();
        file.flush().unwrap();
        let mut output = tempfile::tempfile().unwrap();
        extract(file, "release.tar", output.try_clone().unwrap()).unwrap();
        output.rewind().unwrap();
        let mut bytes = Vec::new();
        output.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"fixture");
    }
}
