//! Shared bounded read for Live offers and text-only gateway routes.
use super::{Error, Result};
use axum::{
    body::{Body, Bytes, to_bytes},
    http::HeaderValue,
};
use flate2::{Decompress, FlushDecompress, Status, read::MultiGzDecoder};
use std::{
    io::{self, Read},
    time::Duration,
};
use tokio::sync::OwnedSemaphorePermit;

const MAX_DECODED: usize = 64 << 20;

fn too_large() -> Error {
    Error::new(413, "invalid_request_error", "Request body is too large")
}

fn unreadable() -> Error {
    Error::new(400, "invalid_request_error", "Failed to read request body")
}

pub(super) async fn read(
    body: Body,
    encoding: Option<&HeaderValue>,
    wire_limit: usize,
    decoded_limit: usize,
    slot: OwnedSemaphorePermit,
) -> Result<(Bytes, OwnedSemaphorePermit)> {
    let bytes = tokio::time::timeout(Duration::from_secs(30), to_bytes(body, wire_limit))
        .await
        .map_err(|_| {
            Error::new(
                408,
                "invalid_request_error",
                "Timed out reading request body",
            )
        })?
        .map_err(|e| {
            if std::error::Error::source(&e)
                .is_some_and(|err| err.is::<http_body_util::LengthLimitError>())
            {
                too_large()
            } else {
                unreadable()
            }
        })?;
    let encoding = encoding
        .map(HeaderValue::to_str)
        .transpose()
        .map_err(|_| unreadable())?
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if encoding.is_empty() || encoding == "identity" {
        return Ok((bytes, slot));
    }
    // Keep the ingress permit on the blocking worker even if the caller disconnects.
    tokio::task::spawn_blocking(move || {
        Ok((
            decode(&encoding, &bytes, MAX_DECODED.min(decoded_limit))?,
            slot,
        ))
    })
    .await
    .map_err(|_| Error::storage())?
}

fn decode(encoding: &str, bytes: &[u8], limit: usize) -> Result<Bytes> {
    let mut output = Vec::new();
    match encoding {
        "gzip" | "x-gzip" => copy_bounded(MultiGzDecoder::new(bytes), limit, &mut output),
        "zstd" => {
            let mut decoder = zstd::stream::read::Decoder::new(bytes).map_err(|_| unreadable())?;
            decoder.window_log_max(23).map_err(|_| unreadable())?;
            copy_bounded(decoder, limit, &mut output)
        }
        "deflate" => inflate(bytes, limit, &mut output),
        _ => return Err(unreadable()),
    }
    .map_err(|_| unreadable())?;
    if output.len() > limit {
        return Err(too_large());
    }
    Ok(Bytes::from(output))
}

fn copy_bounded(reader: impl Read, limit: usize, output: &mut Vec<u8>) -> io::Result<()> {
    reader.take(limit as u64 + 1).read_to_end(output)?;
    Ok(())
}

// Go's "deflate" is a complete zlib stream, including its checksum.
fn inflate(input: &[u8], limit: usize, output: &mut Vec<u8>) -> io::Result<()> {
    let mut decoder = Decompress::new(true);
    let mut chunk = [0; 8192];
    loop {
        let start = decoder.total_in() as usize;
        let before = decoder.total_out();
        let capacity = chunk.len().min(limit + 1 - output.len());
        let status = decoder.decompress(
            &input[start..],
            &mut chunk[..capacity],
            FlushDecompress::None,
        )?;
        let n = (decoder.total_out() - before) as usize;
        output.extend_from_slice(&chunk[..n]);
        if status == Status::StreamEnd || output.len() > limit {
            return Ok(());
        }
        if n == 0 && decoder.total_in() as usize == start {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{
        Compression,
        write::{GzEncoder, ZlibEncoder},
    };
    use std::io::Write;

    #[test]
    fn decoded_limit_counts_the_complete_body_across_chunks_and_frames() {
        let first = [b'a'; 8192];
        let rest = [b'b'; 8193];
        let plain = [first.as_slice(), rest.as_slice()].concat();
        let mut gzip = Vec::new();
        for bytes in [first.as_slice(), rest.as_slice()] {
            let mut stream = GzEncoder::new(&mut gzip, Compression::fast());
            stream.write_all(bytes).unwrap();
            stream.finish().unwrap();
        }
        let mut deflate = ZlibEncoder::new(Vec::new(), Compression::fast());
        deflate.write_all(&plain).unwrap();
        let mut zstd = zstd::stream::encode_all(first.as_slice(), 1).unwrap();
        zstd.extend(zstd::stream::encode_all(rest.as_slice(), 1).unwrap());
        for (name, bytes) in [
            ("gzip", gzip),
            ("deflate", deflate.finish().unwrap()),
            ("zstd", zstd),
        ] {
            assert_eq!(
                decode(name, &bytes, plain.len()).ok().as_deref(),
                Some(plain.as_slice())
            );
            assert_eq!(decode(name, &bytes, plain.len() - 1).unwrap_err().0, 413);
        }
    }
}
