use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) enum Records {
    Locales,
    History,
}

impl Records {
    pub(super) const ALL: [Self; 2] = [Self::Locales, Self::History];
    pub(super) fn table(self) -> &'static str {
        match self {
            Self::Locales => "notification_email_locales",
            Self::History => "notification_email_history",
        }
    }
    fn prefixes(self) -> [&'static str; 2] {
        match self {
            Self::Locales => [
                "notification_email_locale:user:",
                "notification_email_locale:email:",
            ],
            Self::History => [
                "notification_email_preference:",
                "notification_email_delivery:",
            ],
        }
    }
}

impl Stage {
    pub(super) async fn collect_notification_records(
        &mut self,
        pg: &mut PgConnection,
        kind: Records,
    ) -> Result<i64> {
        let mut count = 0i64;
        // A NUL separates the two text fields. PostgreSQL text excludes NUL.
        let mut rows = sqlx::query_as::<_,(String,Option<String>)>(
            "SELECT key, CASE WHEN octet_length(key)::bigint + octet_length(value) + 1 <= $1 THEN value END
             FROM public.settings WHERE starts_with(key,$2) OR starts_with(key,$3) ORDER BY key"
        ).bind(MAX_ROW as i64).bind(kind.prefixes()[0]).bind(kind.prefixes()[1]).fetch(pg);
        while let Some((key, value)) = rows.try_next().await? {
            let mut frame = key.into_bytes();
            frame.push(0);
            frame.extend_from_slice(
                value
                    .context("notification setting exceeds migration bound")?
                    .as_bytes(),
            );
            self.write_frame(kind.table(), &frame)?;
            count += 1;
        }
        self.write_frame(kind.table(), b"\0")?;
        self.write_frame(kind.table(), &count.to_be_bytes())?;
        Ok(count)
    }

    pub(super) async fn install_notification_records(
        &mut self,
        path: &Path,
        kind: Records,
    ) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let mut count = 0i64;
        let table = kind.table();
        let insert =
            format!("INSERT INTO {table}(name,value) VALUES(?,?) ON CONFLICT(name) DO NOTHING");
        let select = format!("SELECT value FROM {table} WHERE name=?");
        loop {
            let frame = self.read_frame(table)?;
            if frame.as_slice() == b"\0" {
                break;
            }
            let (key, value) = std::str::from_utf8(&frame)?
                .split_once('\0')
                .context("invalid notification setting")?;
            sqlx::query(&insert)
                .bind(key)
                .bind(value)
                .execute(&mut *tx)
                .await?;
            let stored: String = sqlx::query_scalar(&select)
                .bind(key)
                .fetch_one(&mut *tx)
                .await?;
            ensure!(
                stored == value,
                "notification setting conflicts with source"
            );
            count += 1;
        }
        let expected = i64::from_be_bytes(self.read_frame(table)?.as_slice().try_into()?);
        let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&mut *tx)
            .await?;
        ensure!(
            count == expected && count == total,
            "notification settings count mismatch"
        );
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
