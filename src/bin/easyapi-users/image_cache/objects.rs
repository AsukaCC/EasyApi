//! Read an immutable filesystem export of the old image request objects.
use anyhow::{Context, Result, ensure};
use std::{fs::File, io::Read};
use zeroize::Zeroizing;

pub(super) struct Objects(File);
#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Objects {
    pub(super) fn open() -> Result<Option<Self>> {
        use rustix::fs::{Mode, OFlags, open};
        let Some(path) = std::env::var_os("EASYAPI_LEGACY_IMAGE_OBJECTS_DIR") else {
            return Ok(None);
        };
        let fd = open(
            std::path::Path::new(&path),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .context("cannot open image-tasks snapshot directory")?;
        Ok(Some(Self(fd.into())))
    }
    pub(super) fn read(&self, id: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        use rustix::fs::{Mode, OFlags, openat};
        ensure!(
            easyapi::legacy_image_task::valid_id(id),
            "invalid request object identity"
        );
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        let dir = match openat(&self.0, id, flags | OFlags::DIRECTORY, Mode::empty()) {
            Err(rustix::io::Errno::NOENT) => return Ok(None),
            other => other.context("cannot open image request object directory")?,
        };
        let file: File = match openat(dir, "request", flags, Mode::empty()) {
            Err(rustix::io::Errno::NOENT) => return Ok(None),
            other => other.context("cannot open image request object")?.into(),
        };
        let limit = 256 << 20;
        let info = file.metadata()?;
        ensure!(
            info.is_file() && info.len() <= limit,
            "invalid image request snapshot file"
        );
        let mut bytes = Zeroizing::new(Vec::new());
        file.take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 == info.len() && !bytes.is_empty(),
            "invalid image request snapshot length"
        );
        Ok(Some(bytes))
    }
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
impl Objects {
    pub(super) fn open() -> Result<Option<Self>> {
        Ok(None)
    }
    pub(super) fn read(&self, _: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        anyhow::bail!("unsupported snapshot platform")
    }
}
