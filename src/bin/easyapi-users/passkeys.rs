use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;
use zeroize::Zeroizing;

const COUNTS: &str = "passkey-counts";
const HANDLES: &str = "SELECT user_id id,user_id,encode(user_handle,'hex') identifier,created_at FROM public.passkey_user_handles";
const CREDENTIALS: &str = "SELECT id,user_id,encode(credential_id,'hex') identifier,name,credential_data,last_used_at,created_at,updated_at FROM public.passkey_credentials";

impl Stage {
    pub(super) async fn collect_passkeys(
        &mut self,
        pg: &mut PgConnection,
        handles: i64,
        credentials: i64,
    ) -> Result<()> {
        self.write_frame(COUNTS, &serde_json::to_vec(&[handles, credentials])?)?;
        let enabled: Option<bool> = sqlx::query_scalar(
            "SELECT value='true' FROM public.settings WHERE key='passkey_enabled'",
        )
        .fetch_optional(&mut *pg)
        .await?;
        self.write_frame("passkey-enabled", &serde_json::to_vec(&enabled)?)?;
        for (kind, projection, expected) in [
            ("handle", HANDLES, handles),
            ("credential", CREDENTIALS, credentials),
        ] {
            let query = format!(
                "SELECT CASE WHEN octet_length(doc)<={MAX_ROW} THEN doc END FROM
                (SELECT id,row_to_json(p)::text doc FROM ({projection}) p) r ORDER BY id"
            );
            let mut rows = sqlx::query_scalar::<_, Option<String>>(&query).fetch(&mut *pg);
            let mut n = 0;
            while let Some(row) = rows
                .try_next()
                .await
                .context("cannot read passkey snapshot")?
            {
                let raw =
                    Zeroizing::new(row.context("passkey snapshot row exceeds migration bound")?);
                self.write_frame(&format!("passkey:{kind}:{n}"), raw.as_bytes())?;
                n += 1;
            }
            ensure!(n == expected, "passkey snapshot count mismatch");
        }
        Ok(())
    }

    pub(super) async fn install_passkeys(
        &mut self,
        path: &Path,
        store: &easyapi::Store,
    ) -> Result<()> {
        let [handles, credentials]: [i64; 2] = serde_json::from_slice(&self.read_frame(COUNTS)?)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let enabled: Option<bool> = serde_json::from_slice(&self.read_frame("passkey-enabled")?)?;
        let stored:Option<bool>=sqlx::query_scalar("UPDATE panel_settings SET passkey_enabled=? WHERE singleton=1 RETURNING passkey_enabled")
            .bind(enabled).fetch_one(&mut *tx).await?;
        ensure!(stored == enabled, "passkey setting readback mismatch");
        for (kind, count) in [("handle", handles), ("credential", credentials)] {
            for n in 0..count {
                let raw = self.read_frame(&format!("passkey:{kind}:{n}"))?;
                store
                    .import_passkey_archive(&mut tx, &self.source, kind, &raw)
                    .await?;
            }
        }
        let recorded = sqlx::query(
            "INSERT INTO legacy_passkey_manifest(singleton,source_id,handles,credentials)
            SELECT 1,?,?,? WHERE (SELECT count(*) FROM legacy_passkey_archive WHERE kind='handle')=?
            AND (SELECT count(*) FROM legacy_passkey_archive WHERE kind='credential')=?",
        )
        .bind(&self.source)
        .bind(handles)
        .bind(credentials)
        .bind(handles)
        .bind(credentials)
        .execute(&mut *tx)
        .await?;
        ensure!(
            recorded.rows_affected() == 1,
            "passkey destination count mismatch"
        );
        tx.commit().await?;
        Ok(())
    }
}
