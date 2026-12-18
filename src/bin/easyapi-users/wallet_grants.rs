//! Grant inventory and per-owner opening reconciliation. Never authorize spending here.
use super::{
    archive::open_copy,
    stage::{MAX_ROW, Stage},
};
use anyhow::{Context, Result, ensure};
use easyapi::wallet::{Amount, recharge_tiers, tier_values};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection, SqliteConnection};
use std::path::Path;

#[derive(Serialize)]
pub(super) struct Audit {
    records: i64,
    owners: i64,
    owners_with_difference: i64,
    setting_rows: i64,
}
pub(super) struct Snapshot {
    records: i64,
    owners: i64,
    policy: Policy,
}
#[derive(Default)]
struct Policy {
    tiers: String,
    affiliate: bool,
    admin_rebate: bool,
    rows: i64,
}

const SHAPE:&str="SELECT count(*)=14 FROM information_schema.columns WHERE table_schema='public' AND table_name='wallet_bonus_grants' AND (
    (column_name='expires_at' AND data_type='timestamp with time zone' AND is_nullable='YES') OR (is_nullable='NO' AND (
    (column_name IN ('id','user_id') AND data_type='uuid') OR (column_name IN ('created_at','updated_at') AND data_type='timestamp with time zone') OR
    (column_name IN ('original_amount','remaining_amount','frozen_amount','spent_amount','expired_amount','reversed_amount') AND data_type='numeric' AND numeric_precision=20 AND numeric_scale=8) OR
    (data_type='character varying' AND (column_name,character_maximum_length) IN (('source_type',40),('source_id',128),('status',20))))))";
const GRANTS:&str="SELECT row_to_json(r)::text FROM (SELECT id,user_id,original_amount::text,remaining_amount::text,frozen_amount::text,spent_amount::text,expired_amount::text,reversed_amount::text,source_type,source_id,status,
    (extract(epoch FROM created_at)*1000000)::bigint created_at_us,(extract(epoch FROM updated_at)*1000000)::bigint updated_at_us,(extract(epoch FROM expires_at)*1000000)::bigint expires_at_us FROM public.wallet_bonus_grants) r";
const OWNERS:&str="SELECT row_to_json(r)::text FROM (SELECT u.id user_id,u.bonus_balance::text opening_bonus,u.frozen_bonus_balance::text opening_frozen,
    count(g.id) records,coalesce(sum(g.remaining_amount),0.00000000)::text batch_remaining,coalesce(sum(g.frozen_amount),0.00000000)::text batch_frozen
    FROM public.users u LEFT JOIN public.wallet_bonus_grants g ON u.id=g.user_id GROUP BY u.id) r";

#[derive(sqlx::FromRow, Deserialize, PartialEq)]
struct Grant {
    id: String,
    user_id: String,
    original_amount: String,
    remaining_amount: String,
    frozen_amount: String,
    spent_amount: String,
    expired_amount: String,
    reversed_amount: String,
    source_type: String,
    source_id: String,
    status: String,
    created_at_us: i64,
    updated_at_us: i64,
    expires_at_us: Option<i64>,
}
#[derive(Deserialize)]
struct Owner {
    user_id: String,
    records: i64,
    opening_bonus: String,
    opening_frozen: String,
    batch_remaining: String,
    batch_frozen: String,
}

fn amount(raw: &str) -> Result<Amount> {
    Amount::parse(raw)
        .filter(|n| n.text() == raw)
        .context("invalid grant amount")
}
impl Grant {
    async fn install(&self, db: &mut SqliteConnection) -> Result<()> {
        let mut total = Amount::default();
        for s in [
            &self.remaining_amount,
            &self.frozen_amount,
            &self.spent_amount,
            &self.expired_amount,
            &self.reversed_amount,
        ] {
            let n = amount(s)?;
            ensure!(n >= Amount::default(), "negative grant bucket");
            total.add(n).context("grant bucket total overflow")?;
        }
        let original = amount(&self.original_amount)?;
        ensure!(
            original > Amount::default() && total <= original,
            "invalid grant lifecycle total"
        );
        for us in [
            Some(self.created_at_us),
            Some(self.updated_at_us),
            self.expires_at_us,
        ]
        .into_iter()
        .flatten()
        {
            ensure!(
                chrono::DateTime::from_timestamp_micros(us).is_some(),
                "grant date out of range"
            );
        }
        let saved:Grant=sqlx::query_as("INSERT INTO wallet_bonus_grants(id,user_id,original_amount,remaining_amount,frozen_amount,spent_amount,expired_amount,reversed_amount,source_type,source_id,status,created_at_us,updated_at_us,expires_at_us) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING *")
            .bind(&self.id).bind(&self.user_id).bind(&self.original_amount).bind(&self.remaining_amount).bind(&self.frozen_amount).bind(&self.spent_amount).bind(&self.expired_amount).bind(&self.reversed_amount).bind(&self.source_type).bind(&self.source_id).bind(&self.status).bind(self.created_at_us).bind(self.updated_at_us).bind(self.expires_at_us)
            .fetch_one(db).await.context("cannot install grant: check identity, owner and source uniqueness")?;
        ensure!(saved == *self, "grant row mismatch");
        Ok(())
    }
}
impl Owner {
    async fn reconcile(&self, db: &mut SqliteConnection) -> Result<bool> {
        let opening: (String, String) = sqlx::query_as(
            "SELECT bonus_balance,frozen_bonus_balance FROM wallet_balances WHERE user_id=?",
        )
        .bind(&self.user_id)
        .fetch_one(&mut *db)
        .await?;
        ensure!(
            opening.0 == self.opening_bonus && opening.1 == self.opening_frozen,
            "grant owner opening mismatch"
        );
        let (mut count, mut remaining, mut frozen) = (0i64, Amount::default(), Amount::default());
        let mut rows = sqlx::query_as::<_, (String, String)>(
            "SELECT remaining_amount,frozen_amount FROM wallet_bonus_grants WHERE user_id=?",
        )
        .bind(&self.user_id)
        .fetch(&mut *db);
        while let Some((r, f)) = rows.try_next().await? {
            remaining
                .add(amount(&r)?)
                .context("grant balance overflow")?;
            frozen
                .add(amount(&f)?)
                .context("frozen grant balance overflow")?;
            count += 1;
        }
        drop(rows);
        ensure!(
            self.records == count
                && self.batch_remaining == remaining.text()
                && self.batch_frozen == frozen.text(),
            "grant projection differs from source owner totals"
        );
        let matches =
            self.opening_bonus == self.batch_remaining && self.opening_frozen == self.batch_frozen;
        let n=sqlx::query("INSERT INTO legacy_grant_openings(user_id,records,opening_bonus,opening_frozen,batch_remaining,batch_frozen,matches_opening) VALUES(?,?,?,?,?,?,?)").bind(&self.user_id).bind(count).bind(&self.opening_bonus).bind(&self.opening_frozen).bind(&self.batch_remaining).bind(&self.batch_frozen).bind(matches).execute(db).await?.rows_affected();
        ensure!(n == 1, "grant owner audit missing");
        Ok(matches)
    }
}

impl Policy {
    async fn collect(pg: &mut PgConnection) -> Result<Self> {
        let shape:bool=sqlx::query_scalar("SELECT count(*)=2 FROM information_schema.columns WHERE table_schema='public' AND table_name='settings' AND is_nullable='NO' AND ((column_name='key' AND data_type='character varying' AND character_maximum_length=100) OR (column_name='value' AND data_type='text'))").fetch_one(&mut *pg).await?;
        ensure!(shape, "unsupported wallet settings schema");
        let mut p = Self {
            tiers: "[]".into(),
            ..Default::default()
        };
        let mut seen = std::collections::BTreeSet::new();
        let mut rows=sqlx::query_as::<_,(String,Option<String>)>("SELECT key,CASE WHEN octet_length(value)<= $1 THEN value END FROM public.settings WHERE key IN ('recharge_bonus_percent_tiers','affiliate_enabled','affiliate_admin_recharge_enabled')").bind(MAX_ROW as i32).fetch(pg);
        while let Some((key, raw)) = rows.try_next().await? {
            ensure!(seen.insert(key.clone()), "duplicate wallet policy key");
            let raw = raw.context("wallet setting exceeds migration bound")?;
            match key.as_str() {
                "recharge_bonus_percent_tiers" => {
                    p.tiers = serde_json::to_string(&tier_values(recharge_tiers(&raw)?))?
                }
                "affiliate_enabled" | "affiliate_admin_recharge_enabled" => {
                    let flag = match raw.as_str() {
                        "true" => true,
                        "false" => false,
                        _ => anyhow::bail!("invalid wallet policy switch"),
                    };
                    if key == "affiliate_enabled" {
                        p.affiliate = flag;
                    } else {
                        p.admin_rebate = flag;
                    }
                }
                _ => unreachable!(),
            }
        }
        p.rows = seen.len() as i64;
        Ok(p)
    }
}
impl Stage {
    pub(super) async fn collect_grants(&mut self, pg: &mut PgConnection) -> Result<()> {
        ensure!(
            sqlx::query_scalar::<_, bool>(SHAPE)
                .fetch_one(&mut *pg)
                .await?,
            "unsupported wallet grant schema"
        );
        let (records,owners):(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM public.wallet_bonus_grants),(SELECT count(*) FROM public.users)").fetch_one(&mut *pg).await?;
        for (query, label, expected) in
            [(GRANTS, "grant", records), (OWNERS, "grant-owner", owners)]
        {
            let mut rows = sqlx::query_scalar::<_, String>(query).fetch(&mut *pg);
            let mut n = 0;
            while let Some(raw) = rows.try_next().await? {
                ensure!(raw.len() <= MAX_ROW, "grant frame exceeds migration bound");
                self.write_frame(&format!("{label}:{n}"), raw.as_bytes())?;
                n += 1;
            }
            ensure!(n == expected, "grant inventory changed");
        }
        self.grants = Some(Snapshot {
            records,
            owners,
            policy: Policy::collect(pg).await?,
        });
        Ok(())
    }
    pub(super) async fn install_grants(&mut self, path: &Path) -> Result<Audit> {
        let Snapshot {
            records,
            owners,
            policy,
        } = self.grants.take().context("missing grant snapshot")?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        let legacy:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM installation i JOIN legacy_wallet_history_manifest h USING(singleton) WHERE i.native_dispatch=0 AND h.source_id=?)").bind(&self.source).fetch_one(&mut *tx).await?;
        ensure!(legacy, "grant snapshot source mismatch");
        for n in 0..records {
            let row: Grant = serde_json::from_slice(&self.read_frame(&format!("grant:{n}"))?)?;
            row.install(&mut tx).await?;
        }
        let mut differences = 0i64;
        for n in 0..owners {
            let row: Owner =
                serde_json::from_slice(&self.read_frame(&format!("grant-owner:{n}"))?)?;
            differences += i64::from(!row.reconcile(&mut tx).await?);
        }
        let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM wallet_bonus_grants),(SELECT count(*) FROM users),(SELECT count(*) FROM legacy_grant_openings)").fetch_one(&mut *tx).await?;
        ensure!(
            counts == (records, owners, owners),
            "incomplete grant or owner inventory"
        );
        let saved:(String,bool,bool)=sqlx::query_as("INSERT INTO wallet_recharge_policy(singleton,tiers,affiliate_enabled,admin_rebate_enabled) VALUES(1,?,?,?) RETURNING tiers,affiliate_enabled,admin_rebate_enabled").bind(&policy.tiers).bind(policy.affiliate).bind(policy.admin_rebate).fetch_one(&mut *tx).await?;
        ensure!(
            saved == (policy.tiers, policy.affiliate, policy.admin_rebate),
            "recharge policy mismatch"
        );
        let n=sqlx::query("INSERT INTO legacy_grant_manifest(singleton,source_id,records,owners,owners_with_difference,setting_rows) VALUES(1,?,?,?,?,?)").bind(&self.source).bind(records).bind(owners).bind(differences).bind(policy.rows).execute(&mut *tx).await?.rows_affected();
        ensure!(n == 1, "missing grant manifest");
        tx.commit().await?;
        db.close().await?;
        Ok(Audit {
            records,
            owners,
            owners_with_difference: differences,
            setting_rows: policy.rows,
        })
    }
}
