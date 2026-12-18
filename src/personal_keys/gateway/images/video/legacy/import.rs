use super::*;
use anyhow::{Context, ensure};
use uuid::Uuid;

fn uuid(s: &str) -> anyhow::Result<&str> {
    ensure!(
        Uuid::parse_str(s).is_ok_and(|u| !u.is_nil() && u.to_string() == s),
        "invalid historical video reference"
    );
    Ok(s)
}
impl Store {
    pub async fn import_grok_video_debit(
        &self,
        db: &mut sqlx::SqliteConnection,
        key: &str,
        stable: &str,
    ) -> anyhow::Result<()> {
        ensure!(
            stable
                .strip_prefix("grok-video:")
                .is_some_and(|id| !id.is_empty()),
            "invalid historical video charge"
        );
        sqlx::query("INSERT INTO legacy_grok_video_debits(key_id,charge_tag) VALUES(?,?)")
            .bind(uuid(key)?)
            .bind(charge_tag(self, stable))
            .execute(db)
            .await
            .context("cannot restore historical video charge identity")?;
        Ok(())
    }

    pub async fn import_grok_video_cache(
        &self,
        db: &mut sqlx::SqliteConnection,
        source: &str,
        raw: &str,
        value: &str,
        expires_ms: i64,
    ) -> anyhow::Result<bool> {
        let mut key = None;
        let mut charge = None;
        let (kind, value) = if let Some(rest) = raw.strip_prefix(BINDING) {
            let (group, hash) = rest
                .split_once(":openai:grok-video:")
                .context("invalid historical video binding")?;
            if !group.is_empty() {
                uuid(group)?;
            }
            ensure!(
                hash.len() == 16
                    && hash
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "invalid historical video binding hash"
            );
            ("binding", uuid(value)?.to_owned())
        } else {
            let rest = raw
                .strip_prefix(PENDING)
                .or_else(|| raw.strip_prefix(CLAIM))
                .context("unknown video cache namespace")?;
            let mut parts = rest.splitn(3, ':');
            uuid(parts.next().unwrap_or(""))?;
            let key_id = uuid(parts.next().unwrap_or(""))?;
            let id = parts
                .next()
                .filter(|s| !s.is_empty() && s.trim() == *s && !s.chars().any(char::is_control))
                .context("invalid historical video task")?;
            if raw.starts_with(PENDING) {
                let p: Pending = serde_json::from_str(value)
                    .ok()
                    .context("invalid historical video quote")?;
                ensure!(
                    [
                        &p.model,
                        &p.billing_model,
                        &p.original_model,
                        &p.upstream_model
                    ]
                    .into_iter()
                    .all(|s| s.is_empty() || crate::accounts::openai_ws::model_name(s)),
                    "invalid historical video model"
                );
                ("pending", serde_json::to_string(&p)?)
            } else {
                ensure!(value == "1", "invalid historical video claim");
                key = Some(key_id);
                charge = Some(charge_tag(self, &stable_id(id)));
                ("claim", value.into())
            }
        };
        let tag = index(self, raw);
        let inserted=sqlx::query("INSERT INTO legacy_grok_video_cache(tag,kind,source_id,value,expires_ms,key_id,charge_tag) VALUES(?,?,?,?,?,?,?) ON CONFLICT(tag) DO NOTHING")
            .bind(&tag).bind(kind).bind(source).bind(&value).bind(expires_ms).bind(key).bind(&charge).execute(&mut *db).await?.rows_affected();
        // SCAN may yield a key twice, even against an immutable source.
        let same:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM legacy_grok_video_cache WHERE tag=? AND kind=? AND source_id=? AND value=? AND expires_ms=? AND key_id IS ? AND charge_tag IS ?)")
            .bind(tag).bind(kind).bind(source).bind(value).bind(expires_ms).bind(key).bind(charge).fetch_one(db).await?;
        ensure!(same, "conflicting historical video cache records");
        Ok(inserted == 1)
    }
}
