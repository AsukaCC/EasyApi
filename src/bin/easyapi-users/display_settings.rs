//! A set of legal documents (or a site's logo/homepage) may exceed a single
//! encrypted spool frame. Keep the source text intact, including JSON whitespace.
use super::stage::{MAX_ROW, Stage};
use anyhow::{Result, ensure};
use sqlx::PgConnection;
use zeroize::Zeroizing;

const CHUNKED: &[u8] = b"\0chunks:";

impl Stage {
    pub(super) async fn collect_display_setting(
        &mut self,
        pg: &mut PgConnection,
        name: &str,
    ) -> Result<()> {
        let chunk_size = MAX_ROW as i32;
        let row: Option<(i32, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT octet_length(data), CASE WHEN octet_length(data)<=$2 THEN data END
             FROM (SELECT convert_to(value,'UTF8') data FROM public.settings WHERE key=$1) setting",
        )
        .bind(name)
        .bind(chunk_size)
        .fetch_optional(&mut *pg)
        .await?;
        let Some((total, first)) = row else {
            return self.write_frame(name, b"\0");
        };
        if let Some(bytes) = first {
            return self.write_frame(name, if bytes.is_empty() { b"\0\0" } else { &bytes });
        }
        let mut header = CHUNKED.to_vec();
        header.extend_from_slice(&total.to_be_bytes());
        self.write_frame(name, &header)?;
        for offset in (0..total).step_by(MAX_ROW) {
            let len = chunk_size.min(total - offset);
            let bytes: Vec<u8> = sqlx::query_scalar(
                "SELECT substr(convert_to(value,'UTF8'),$2,$3) FROM public.settings WHERE key=$1",
            )
            .bind(name)
            .bind(offset + 1)
            .bind(len)
            .fetch_one(&mut *pg)
            .await?;
            ensure!(
                bytes.len() == len as usize,
                "display setting source length mismatch"
            );
            self.write_frame(&format!("{name}:{offset}"), &bytes)?;
        }
        Ok(())
    }

    pub(super) fn read_setting_value(&mut self, name: &str) -> Result<Zeroizing<Vec<u8>>> {
        let header = self.read_frame(name)?;
        let Some(size) = header.strip_prefix(CHUNKED) else {
            return Ok(header);
        };
        let total = i32::from_be_bytes(size.try_into()?) as i64;
        ensure!(total > MAX_ROW as i64, "invalid display setting length");
        let mut value = Zeroizing::new(Vec::new());
        for offset in (0..total).step_by(MAX_ROW) {
            let part = self.read_frame(&format!("{name}:{offset}"))?;
            ensure!(
                part.len() as i64 == (total - offset).min(MAX_ROW as i64),
                "display setting chunk length mismatch"
            );
            value.try_reserve(part.len())?;
            value.extend_from_slice(&part);
        }
        Ok(value)
    }
}
