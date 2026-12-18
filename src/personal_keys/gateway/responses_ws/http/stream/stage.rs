//! Attempt-local SSE bytes. An unlinked temporary file is closed on every exit path.
use super::{Output, Result};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

pub(super) const MAX_BYTES: usize = 8 << 20;
const MEMORY_LIMIT: usize = 64 << 10;

#[derive(Default)]
pub(in super::super) struct Stage {
    len: usize,
    memory: Vec<u8>,
    file: Option<tokio::fs::File>,
    memory_only: bool,
}

impl Stage {
    pub(in super::super) async fn push(&mut self, bytes: &[u8]) -> std::io::Result<bool> {
        if bytes.len() > MAX_BYTES - self.len {
            return Ok(false);
        }
        if self.file.is_none() && !self.memory_only && self.len + bytes.len() > MEMORY_LIMIT {
            match tokio::task::spawn_blocking(tempfile::tempfile).await? {
                Ok(file) => {
                    let mut file = tokio::fs::File::from_std(file);
                    file.write_all(&self.memory).await?;
                    self.file = Some(file);
                    self.memory = Vec::new();
                }
                Err(_) => self.memory_only = true,
            }
        }
        if let Some(file) = self.file.as_mut() {
            file.write_all(bytes).await?;
        } else {
            self.memory.extend_from_slice(bytes);
        }
        self.len += bytes.len();
        Ok(true)
    }

    pub(in super::super) async fn commit(self, out: &mut Output<'_>) -> Result<()> {
        if let Some(mut file) = self.file {
            file.rewind().await.map_err(|_| super::upstream())?;
            let mut remaining = self.len;
            while remaining > 0 {
                let mut bytes = vec![0; remaining.min(MEMORY_LIMIT)];
                file.read_exact(&mut bytes)
                    .await
                    .map_err(|_| super::upstream())?;
                remaining -= bytes.len();
                out.send(bytes, false).await;
            }
        } else if !self.memory.is_empty() {
            out.send(self.memory, false).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn spill_is_bounded_and_preserves_the_first_and_last_bytes() {
        let mut stage = Stage::default();
        let initial = vec![b'x'; MEMORY_LIMIT];
        assert!(stage.push(&initial).await.unwrap());
        assert!(stage.file.is_none());
        assert!(stage.push(b"end").await.unwrap());
        assert!(stage.memory.is_empty());
        assert!(!stage.push(&vec![0; MAX_BYTES]).await.unwrap());
        assert_eq!(stage.len, MEMORY_LIMIT + 3);
        let file = stage.file.as_mut().unwrap();
        file.rewind().await.unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).await.unwrap();
        assert_eq!(bytes, [initial.as_slice(), b"end"].concat());
    }
}
