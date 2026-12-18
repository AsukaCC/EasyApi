//! Offline related-row snapshots. No panel or gateway query uses these records.
use super::stage::{MAX_ROW, Stage, Stats};
use super::{Mode, identities};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sqlx::{PgConnection, SqliteConnection};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
};
use zeroize::Zeroizing;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Group,
    Grant,
    Subscription,
    Identity,
    Channel,
    Key,
}
impl Kind {
    pub fn for_mode(mode: Mode, candidate: bool) -> &'static [Self] {
        match mode {
            Mode::Groups | Mode::Access => &[Self::Group, Self::Grant, Self::Subscription],
            Mode::Identities => &[Self::Identity, Self::Channel],
            Mode::StageKeys | Mode::CheckKeys => &[Self::Group, Self::Key],
            Mode::RehearseKeys if candidate => &[
                Self::Group,
                Self::Grant,
                Self::Subscription,
                Self::Key,
                Self::Identity,
                Self::Channel,
            ],
            Mode::RehearseKeys => &[Self::Group, Self::Grant, Self::Subscription, Self::Key],
            _ => &[],
        }
    }
    fn tables(self) -> (&'static str, &'static str) {
        match self {
            Self::Group => ("groups", "legacy_group_stage"),
            Self::Grant => ("user_allowed_groups", "legacy_grant_stage"),
            Self::Subscription => ("user_subscriptions", "legacy_subscription_stage"),
            Self::Identity => ("auth_identities", "legacy_identity_stage"),
            Self::Channel => ("auth_identity_channels", "legacy_identity_channel_stage"),
            Self::Key => ("api_keys", "legacy_personal_key_stage"),
        }
    }
    pub(super) fn frame(self, n: u64) -> String {
        format!("spool:{}:{n}", self.tables().0)
    }
}

// Only IDs are projected into indexes. Keep the complete PG row in its original JSONB
// text representation: decimal usage, NULLs, microseconds and extension fields survive.
#[derive(Deserialize)]
struct Refs<'a> {
    id: Option<&'a str>,
    user_id: Option<&'a str>,
    group_id: Option<&'a str>,
    assigned_by: Option<&'a str>,
    identity_id: Option<&'a str>,
}

impl Stage {
    pub(super) fn write_frame(&mut self, key: &str, row: &[u8]) -> Result<()> {
        ensure!(
            !row.is_empty() && row.len() <= MAX_ROW,
            "invalid source projection size"
        );
        let blob = self.seal(key, row)?;
        self.spool.write_all(&(blob.len() as u32).to_be_bytes())?;
        self.spool.write_all(&blob)?;
        Ok(())
    }
    #[track_caller]
    pub(super) fn read_frame(&mut self, key: &str) -> Result<Zeroizing<Vec<u8>>> {
        let mut size = [0; 4];
        self.spool.read_exact(&mut size)?;
        let size = u32::from_be_bytes(size) as usize;
        ensure!(
            (41..=MAX_ROW + 40).contains(&size),
            "invalid related spool frame"
        );
        let mut blob = vec![0; size];
        self.spool.read_exact(&mut blob)?;
        let site = std::panic::Location::caller();
        self.open_row(key, &blob).with_context(|| {
            format!(
                "cannot authenticate migration frame at {}:{}",
                site.file(),
                site.line()
            )
        })
    }
    pub(super) async fn collect_related(
        &mut self,
        pg: &mut PgConnection,
        counts: &BTreeMap<String, i64>,
    ) -> Result<()> {
        for &kind in Kind::for_mode(self.mode, self.want_history) {
            let table = kind.tables().0;
            let order = if matches!(kind, Kind::Grant) {
                "user_id,group_id"
            } else {
                "id"
            };
            // Identifiers are a closed enum. A server cursor streams one read-only snapshot.
            let document = if matches!(kind, Kind::Key) {
                "CASE WHEN r.deleted_at IS NULL THEN to_jsonb(r) ELSE to_jsonb(r)-'key' END"
            } else {
                "to_jsonb(r)"
            };
            let declare = format!(
                "DECLARE access_rows NO SCROLL CURSOR FOR SELECT CASE WHEN octet_length(({document})::text)<={MAX_ROW} THEN ({document})::text END FROM public.{table} r ORDER BY {order}"
            );
            sqlx::query(&declare)
                .execute(&mut *pg)
                .await
                .context("cannot open source relation cursor")?;
            let mut n = 0;
            loop {
                let page: Vec<Option<String>> =
                    sqlx::query_scalar("FETCH FORWARD 32 FROM access_rows")
                        .fetch_all(&mut *pg)
                        .await
                        .context("cannot read source relation records")?;
                if page.is_empty() {
                    break;
                }
                for raw in page {
                    let row = Zeroizing::new(
                        raw.context("source related record exceeds staging size bound")?,
                    );
                    self.write_frame(&kind.frame(n), row.as_bytes())?;
                    n += 1;
                }
            }
            sqlx::query("CLOSE access_rows")
                .execute(&mut *pg)
                .await
                .context("cannot close source relation cursor")?;
            ensure!(
                counts.get(table).copied() == i64::try_from(n).ok(),
                "source relation snapshot count mismatch"
            );
            self.related_counts[kind as usize] = n;
        }
        Ok(())
    }

    pub(super) async fn apply_related(
        &mut self,
        db: &mut SqliteConnection,
        kind: Kind,
        stats: &mut Stats,
        mut copy: Option<(&easyapi::Store, &mut SqliteConnection)>,
    ) -> Result<()> {
        let (label, table) = kind.tables();
        let n = self.related_counts[kind as usize];
        for i in 0..n {
            let raw = self.read_frame(&kind.frame(i))?;
            let r: Refs = serde_json::from_slice(&raw).context("invalid source related row")?;
            let key = match kind {
                Kind::Grant => format!(
                    "{label}:{}:{}",
                    r.user_id.context("missing grant owner")?,
                    r.group_id.context("missing granted group")?
                ),
                _ => format!("{label}:{}", r.id.context("missing source record ID")?),
            };
            let (insert,select)=match kind {
                Kind::Key=>unreachable!("personal keys have a dedicated handler"),
                Kind::Group=>(sqlx::query("INSERT INTO legacy_group_stage(source_id,group_id,envelope) VALUES(?,?,?) ON CONFLICT DO NOTHING").bind(&self.source).bind(r.id),
                    sqlx::query_scalar("SELECT envelope FROM legacy_group_stage WHERE source_id=? AND group_id=?").bind(&self.source).bind(r.id)),
                Kind::Grant=>(sqlx::query("INSERT INTO legacy_grant_stage(source_id,user_id,group_id,envelope) VALUES(?,?,?,?) ON CONFLICT DO NOTHING").bind(&self.source).bind(r.user_id).bind(r.group_id),
                    sqlx::query_scalar("SELECT envelope FROM legacy_grant_stage WHERE source_id=? AND user_id=? AND group_id=?").bind(&self.source).bind(r.user_id).bind(r.group_id)),
                Kind::Subscription=>(sqlx::query("INSERT INTO legacy_subscription_stage(source_id,subscription_id,user_id,group_id,assigned_by,envelope) VALUES(?,?,?,?,?,?) ON CONFLICT DO NOTHING").bind(&self.source).bind(r.id).bind(r.user_id).bind(r.group_id).bind(r.assigned_by),
                    sqlx::query_scalar("SELECT envelope FROM legacy_subscription_stage WHERE source_id=? AND subscription_id=? AND user_id=? AND group_id=? AND assigned_by IS ?").bind(&self.source).bind(r.id).bind(r.user_id).bind(r.group_id).bind(r.assigned_by)),
                Kind::Identity=>{
                    let tag=identities::identity_tag(self,&raw,false)?;
                    (sqlx::query("INSERT INTO legacy_identity_stage(source_id,identity_id,user_id,lookup_tag,envelope) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING").bind(&self.source).bind(r.id).bind(r.user_id).bind(tag.clone()),
                     sqlx::query_scalar("SELECT envelope FROM legacy_identity_stage WHERE source_id=? AND identity_id=? AND user_id=? AND lookup_tag=?").bind(&self.source).bind(r.id).bind(r.user_id).bind(tag))
                },
                Kind::Channel=>{
                    let tag=identities::identity_tag(self,&raw,true)?;
                    (sqlx::query("INSERT INTO legacy_identity_channel_stage(source_id,channel_id,identity_id,lookup_tag,envelope) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING").bind(&self.source).bind(r.id).bind(r.identity_id).bind(tag.clone()),
                     sqlx::query_scalar("SELECT envelope FROM legacy_identity_channel_stage WHERE source_id=? AND channel_id=? AND identity_id=? AND lookup_tag=?").bind(&self.source).bind(r.id).bind(r.identity_id).bind(tag))
                },
            };
            let verify_group_only = matches!(self.mode, Mode::StageKeys | Mode::CheckKeys);
            let inserted = if copy.is_some() || verify_group_only {
                0
            } else {
                insert
                    .bind(self.seal(&key, &raw)?)
                    .execute(&mut *db)
                    .await
                    .context("cannot stage related record; verify same-source references")?
                    .rows_affected()
            };
            let old: Option<Vec<u8>> = select
                .fetch_optional(&mut *db)
                .await
                .context("cannot verify staged related record")?;
            if let Some(old) = old
                && self.open_row(&key, &old)?.as_slice() == raw.as_slice()
            {
                if let Some((store, dest)) = copy.as_mut() {
                    match kind {
                        Kind::Identity => identities::copy_identity(store, dest, &raw).await?,
                        Kind::Channel => store.project_legacy_identity_channel(dest, &raw).await?,
                        _ => super::access::copy_group_relation(dest, kind, &raw).await?,
                    }
                } else if inserted == 1 {
                    stats.inserted += 1;
                } else if !verify_group_only {
                    stats.unchanged += 1;
                }
            } else {
                stats.conflicts += 1;
            }
        }
        // After all source keys have been visited, excess keys are target-only, even
        // when the source replaced a deleted key and its total row count didn't change.
        let sql = format!("SELECT count(*) FROM {table} WHERE source_id=?");
        let total: i64 = sqlx::query_scalar(&sql)
            .bind(&self.source)
            .fetch_one(db)
            .await
            .context("cannot reconcile staged relation counts")?;
        ensure!(
            total >= n as i64 || stats.conflicts > 0,
            "incomplete staged related snapshot"
        );
        stats.conflicts += (total as u64).saturating_sub(n);
        Ok(())
    }
}
