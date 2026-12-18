use super::{Audit, Cache, Record, Stage};
use anyhow::{Result, ensure};
use sqlx::{PgConnection, SqliteConnection};
use std::collections::HashSet;
use uuid::Uuid;
use zeroize::Zeroizing;

impl Stage {
    pub(super) async fn collect_capacity_bindings(
        &mut self,
        pg: &mut PgConnection,
        cache: &mut Cache,
        audit: &mut Audit,
    ) -> Result<()> {
        let mut cursor = 0;
        loop {
            let (next, keys) = cache.scan_keys("sticky_session:*", cursor).await?;
            let mut page = Vec::new();
            for key in keys {
                let key = Zeroizing::new(key);
                let Some((group, session)) = key
                    .strip_prefix("sticky_session:")
                    .and_then(|k| k.split_once(':'))
                else {
                    continue;
                };
                if session.is_empty() || (!group.is_empty() && Uuid::parse_str(group).is_err()) {
                    continue;
                }
                let (raw, expires_ms) = cache.relative_expiry(&key, 36).await?;
                let Ok(raw_id) = std::str::from_utf8(&raw) else {
                    continue;
                };
                let Ok(id) = Uuid::parse_str(raw_id) else {
                    continue;
                };
                if id.to_string() != raw_id || expires_ms == -2 {
                    continue;
                }
                page.push((
                    id,
                    group.to_owned(),
                    Zeroizing::new(session.to_owned()),
                    expires_ms,
                ));
            }
            let ids: Vec<_> = page.iter().map(|(id, ..)| id.to_string()).collect();
            let native: HashSet<_> = sqlx::query_scalar::<_,String>(
                "SELECT id::text FROM public.accounts WHERE id=ANY($1::text[]::uuid[])
                 AND deleted_at IS NULL AND platform='anthropic' AND type IN ('apikey','oauth','setup-token')",
            ).bind(ids).fetch_all(&mut *pg).await?.into_iter().collect();
            for (account, group, session, expires_ms) in page {
                if native.contains(&account.to_string()) {
                    ensure!(expires_ms >= 0, "native account binding lacks expiry");
                    let index =
                        audit.minute_counters + audit.session_buckets + audit.binding_observations;
                    self.capacity_record(
                        index,
                        Record::Binding {
                            account,
                            group,
                            expires_ms,
                        },
                    )?;
                    self.write_document("anthropic-sticky-member", session.as_bytes())?;
                    audit.binding_observations += 1;
                }
            }
            if next == 0 {
                break;
            }
            cursor = next;
        }
        Ok(())
    }
}

pub(super) async fn install(
    db: &mut SqliteConnection,
    account: Uuid,
    group: &str,
    tag: &[u8],
    expires_ms: i64,
) -> Result<bool> {
    let account = account.to_string();
    let inserted = sqlx::query(
        "INSERT INTO legacy_anthropic_bindings(group_key,session_tag,account_id,expires_ms)
        VALUES(?,?,?,?) ON CONFLICT(group_key,session_tag) DO NOTHING",
    )
    .bind(group)
    .bind(tag)
    .bind(&account)
    .bind(expires_ms)
    .execute(&mut *db)
    .await?
    .rows_affected();
    if inserted == 0 {
        let same: bool=sqlx::query_scalar("SELECT account_id=? AND expires_ms=? FROM legacy_anthropic_bindings WHERE group_key=? AND session_tag=?")
            .bind(account).bind(expires_ms).bind(group).bind(tag).fetch_one(db).await?;
        ensure!(same, "conflicting sticky binding in source snapshot");
    }
    Ok(inserted == 1)
}
