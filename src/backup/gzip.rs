//! Decode the archive produced by the backup service, including its gzip trailer, before SQLite opens it.
use anyhow::{Result, ensure};
use flate2::read::MultiGzDecoder;
use std::io::{self, Read, Write};

pub(super) fn unpack(source: impl Read, output: &mut impl Write) -> Result<()> {
    let mut gz = MultiGzDecoder::new(source);
    let mut header = [0u8; 100];
    gz.read_exact(&mut header)?;
    ensure!(
        header.starts_with(b"SQLite format 3\0"),
        "archive does not contain a SQLite snapshot"
    );
    let page_size = match u16::from_be_bytes([header[16], header[17]]) {
        1 => 65536,
        n if n >= 512 && n.is_power_of_two() => u64::from(n),
        _ => anyhow::bail!("invalid SQLite page size"),
    };
    let pages = u32::from_be_bytes(header[28..32].try_into()?);
    ensure!(
        pages > 0 && header[24..28] == header[92..96],
        "invalid standalone SQLite page count"
    );
    let remaining = u64::from(pages) * page_size - header.len() as u64;
    output.write_all(&header)?;
    let written = io::copy(&mut (&mut gz).take(remaining), output)?;
    ensure!(
        written == remaining && gz.read(&mut [0u8; 1])? == 0,
        "archive length does not match the SQLite snapshot"
    );
    Ok(())
}
