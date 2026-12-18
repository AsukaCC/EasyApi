//! Reconcile migrated Live ownership, session identity, duration, and charges in usage-ID order.
use anyhow::{Context, Result};
use futures_util::{Stream, TryStreamExt};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, SqliteConnection};

#[derive(sqlx::FromRow, Serialize)]
struct Row {
    id: String,
    user_id: String,
    key_id: Option<String>,
    account_id: Option<String>,
    group_id: Option<String>,
    subscription_id: Option<String>,
    billing_type: i64,
    request_id: String,
    session_id: Option<String>,
    model: String,
    requested_model: Option<String>,
    upstream_model: Option<String>,
    measured_us: i64,
    inbound_endpoint: Option<String>,
    upstream_endpoint: Option<String>,
    duration_ms: Option<i64>,
    base: String,
    paid: String,
    billing_mode: Option<String>,
    user_rate: String,
    account_rate: Option<String>,
    account_stats_cost: Option<String>,
    account_points: String,
}

#[derive(Default, PartialEq, Serialize)]
pub(super) struct Audit {
    records: u64,
    with_duration: u64,
    duration_ms: i128,
    base_e10: String,
    paid_e10: String,
    #[serde(skip)]
    digest: [u8; 32],
}

impl Audit {
    pub(super) async fn source(pg: &mut PgConnection) -> Result<Self> {
        let rows = sqlx::query_as("SELECT id::text, user_id::text, api_key_id::text AS key_id,
            account_id::text, group_id::text, subscription_id::text, billing_type::bigint,
            coalesce(request_id,'') AS request_id, session_id, model, requested_model, upstream_model,
            (extract(epoch FROM created_at)*1000000)::bigint AS measured_us, inbound_endpoint,
            upstream_endpoint, duration_ms::bigint, total_cost::text AS base, actual_cost::text AS paid,
            billing_mode,rate_multiplier::text AS user_rate,account_rate_multiplier::text AS account_rate,
            account_stats_cost::text AS account_stats_cost,
            (coalesce(account_stats_cost,total_cost)*coalesce(account_rate_multiplier,1))::text AS account_points
            FROM public.usage_logs WHERE request_type=5 ORDER BY id::text COLLATE \"C\"").fetch(pg);
        Self::summarize(rows).await
    }

    pub(super) async fn installed(db: &mut SqliteConnection) -> Result<Self> {
        let rows = sqlx::query_as("SELECT id, user_id, key_id, doc->>'account_id' AS account_id,
            group_id, doc->>'subscription_id' AS subscription_id, billing_type,
            doc->>'request_id' AS request_id, doc->>'session_id' AS session_id, raw_model AS model,
            original_requested_model AS requested_model, upstream_model, measured_us,
            doc->>'inbound_endpoint' AS inbound_endpoint, admin_doc->>'upstream_endpoint' AS upstream_endpoint,
            duration_ms, base_cost AS base, actual_cost AS paid,
            doc->>'billing_mode' AS billing_mode,doc->'rate_multiplier' AS user_rate,
            nullif(admin_doc->'account_rate_multiplier','null') AS account_rate,
            admin_doc->'account_stats_cost' AS account_stats_cost,doc->'account_billed_points' AS account_points
            FROM legacy_usage_history WHERE kind='live' ORDER BY id COLLATE BINARY").fetch(db);
        Self::summarize(rows).await
    }

    async fn summarize(
        mut rows: impl Stream<Item = Result<Row, sqlx::Error>> + Unpin,
    ) -> Result<Self> {
        let mut audit = Self::default();
        let mut digest = Sha256::new();
        let mut base = 0_i128;
        let mut paid = 0_i128;
        while let Some(mut row) = rows
            .try_next()
            .await
            .context("cannot inventory historical Live usage")?
        {
            let charge = easyapi::usage_cost_e10(&row.base).context("invalid Live base cost")?;
            let debit = easyapi::usage_cost_e10(&row.paid).context("invalid Live actual cost")?;
            base = base
                .checked_add(charge)
                .context("Live base cost exceeds range")?;
            paid = paid
                .checked_add(debit)
                .context("Live actual cost exceeds range")?;
            row.base = charge.to_string();
            row.paid = debit.to_string();
            // Compare the exact decimals as displayed and used for account-side
            // statistics, including the difference between an absent override and zero.
            for value in [
                Some(&mut row.user_rate),
                row.account_rate.as_mut(),
                row.account_stats_cost.as_mut(),
                Some(&mut row.account_points),
            ]
            .into_iter()
            .flatten()
            {
                let decimal: bigdecimal::BigDecimal =
                    value.parse().context("invalid Live pricing field")?;
                anyhow::ensure!(
                    decimal.fractional_digit_count().unsigned_abs() <= 32 && value.len() <= 64,
                    "Live pricing field outside source precision"
                );
                *value = decimal.normalized().to_string();
            }
            audit.records += 1;
            if let Some(duration) = row.duration_ms {
                audit.with_duration += 1;
                audit.duration_ms += i128::from(duration);
            }
            let encoded = serde_json::to_vec(&row)?;
            digest.update((encoded.len() as u64).to_be_bytes());
            digest.update(encoded);
        }
        audit.base_e10 = base.to_string();
        audit.paid_e10 = paid.to_string();
        audit.digest = digest.finalize().into();
        Ok(audit)
    }
}

// Compare each group's effective settings by ID. Identical aggregate counts also
// occur when a switch or a price is accidentally assigned to the wrong group.
#[derive(Default, PartialEq, Serialize)]
pub(super) struct GroupAudit {
    records: u64,
    enabled_active_groups: u64,
    explicit_prices: u64,
    #[serde(skip)]
    digest: [u8; 32],
}

#[derive(sqlx::FromRow, Serialize)]
struct Group {
    id: String,
    status: String,
    removed: bool,
    enabled: Option<bool>,
    price: Option<String>,
}

impl GroupAudit {
    pub(super) async fn source(pg: &mut PgConnection) -> Result<Self> {
        let rows = sqlx::query_as(
            "SELECT id::text, status, deleted_at IS NOT NULL AS removed,
            allow_live AS enabled, audio_realtime_price_per_min::text AS price
            FROM public.groups WHERE platform='openai' ORDER BY id::text COLLATE \"C\"",
        )
        .fetch(pg);
        Self::summarize(rows).await
    }

    pub(super) async fn installed(db: &mut SqliteConnection) -> Result<Self> {
        // -> preserves decimal text including digits lost through SQLite REAL.
        let rows = sqlx::query_as(
            "SELECT id, status, deleted_at IS NOT NULL AS removed,
            CASE WHEN json_type(config)='object' AND json_type(config,'$.allow_live') IS NULL THEN 0
                WHEN json_type(config,'$.allow_live')='true' THEN 1
                WHEN json_type(config,'$.allow_live')='false' THEN 0 END AS enabled,
            CASE WHEN json_type(config)<>'object' THEN 'invalid'
                WHEN json_type(config,'$.audio_realtime_price_per_min') IS NULL THEN NULL
                WHEN json_type(config,'$.audio_realtime_price_per_min')='null' THEN NULL
                WHEN json_type(config,'$.audio_realtime_price_per_min') IN ('integer','real') THEN config->'audio_realtime_price_per_min'
                ELSE 'invalid' END AS price FROM groups
            WHERE platform='openai' ORDER BY id COLLATE BINARY",
        )
        .fetch(db);
        Self::summarize(rows).await
    }

    async fn summarize(
        mut rows: impl Stream<Item = Result<Group, sqlx::Error>> + Unpin,
    ) -> Result<Self> {
        let mut audit = Self::default();
        let mut digest = Sha256::new();
        while let Some(mut group) = rows
            .try_next()
            .await
            .context("cannot inventory Live group settings")?
        {
            let enabled = group.enabled.context("invalid Live group switch")?;
            if let Some(raw) = group.price {
                let price = easyapi::wallet::Amount::from_decimal_text(&raw)
                    .filter(|v| *v >= easyapi::wallet::Amount::default())
                    .context("invalid Live minute price")?;
                group.price = Some(price.text());
                audit.explicit_prices += 1;
            }
            audit.records += 1;
            audit.enabled_active_groups +=
                u64::from(!group.removed && group.status == "active" && enabled);
            let encoded = serde_json::to_vec(&group)?;
            digest.update((encoded.len() as u64).to_be_bytes());
            digest.update(encoded);
        }
        audit.digest = digest.finalize().into();
        Ok(audit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;
    use sqlx::Connection;

    fn row(user: &str, paid: &str) -> Row {
        Row {
            id: "fixture-row".into(),
            user_id: user.into(),
            key_id: None,
            account_id: None,
            group_id: None,
            subscription_id: None,
            billing_type: 0,
            request_id: "fixture-call".into(),
            session_id: None,
            model: "fixture-model".into(),
            requested_model: Some("fixture-public".into()),
            upstream_model: Some("fixture-upstream".into()),
            measured_us: 1_234_567,
            inbound_endpoint: Some("/v1/live".into()),
            upstream_endpoint: Some("/backend-api/codex/realtime/calls".into()),
            duration_ms: Some(1200),
            base: "1.0000000000".into(),
            paid: paid.into(),
            billing_mode: Some("per_request".into()),
            user_rate: "1.0".into(),
            account_rate: None,
            account_stats_cost: None,
            account_points: "1.0".into(),
        }
    }

    #[tokio::test]
    async fn group_projection_compares_effective_defaults_and_exact_prices() {
        let mut db = SqliteConnection::connect(":memory:").await.unwrap();
        sqlx::query("CREATE TABLE groups(id TEXT, status TEXT, deleted_at TEXT, config TEXT, platform TEXT)")
            .execute(&mut db).await.unwrap();
        let insert = |config: &str| {
            sqlx::query("INSERT INTO groups VALUES('fixture','active',NULL,?,'openai')")
                .bind(config.to_owned())
        };
        insert("{}").execute(&mut db).await.unwrap();
        let defaults = GroupAudit::installed(&mut db).await.unwrap();
        sqlx::query("DELETE FROM groups")
            .execute(&mut db)
            .await
            .unwrap();
        insert(r#"{"allow_live":false,"audio_realtime_price_per_min":null}"#)
            .execute(&mut db)
            .await
            .unwrap();
        assert!(defaults == GroupAudit::installed(&mut db).await.unwrap());
        sqlx::query("DELETE FROM groups")
            .execute(&mut db)
            .await
            .unwrap();
        insert(r#"{"allow_live":true,"audio_realtime_price_per_min":0}"#)
            .execute(&mut db)
            .await
            .unwrap();
        let free = GroupAudit::installed(&mut db).await.unwrap();
        assert_eq!(free.explicit_prices, 1);
        assert_eq!(free.enabled_active_groups, 1);
        assert!(free != defaults);
    }

    #[tokio::test]
    async fn installed_live_pricing_retains_decimal_digits_and_null_overrides() {
        let mut db = SqliteConnection::connect(":memory:").await.unwrap();
        sqlx::query("CREATE TABLE legacy_usage_history(id TEXT,user_id TEXT,key_id TEXT,group_id TEXT,
            billing_type INTEGER,doc TEXT,admin_doc TEXT,raw_model TEXT,duration_ms INTEGER,base_cost TEXT,actual_cost TEXT,kind TEXT,
            original_requested_model TEXT,upstream_model TEXT,measured_us INTEGER)")
            .execute(&mut db).await.unwrap();
        let mut expected = row("fixture-a", "0.1");
        expected.account_rate = Some("0.0001".into());
        expected.account_stats_cost = Some("9876543210.0000000001".into());
        expected.account_points = "987654.32100000000001".into();
        sqlx::query("INSERT INTO legacy_usage_history VALUES(?,?,NULL,NULL,0,?,?,?,?,?,?,'live',?,?,?)")
            .bind(&expected.id).bind(&expected.user_id)
            .bind(r#"{"request_id":"fixture-call","inbound_endpoint":"/v1/live","billing_mode":"per_request","rate_multiplier":1,"account_billed_points":987654.32100000000001}"#)
            .bind(r#"{"upstream_endpoint":"/backend-api/codex/realtime/calls","account_rate_multiplier":0.0001,"account_stats_cost":9876543210.0000000001}"#)
            .bind(&expected.model).bind(expected.duration_ms).bind(&expected.base).bind(&expected.paid)
            .bind(&expected.requested_model).bind(&expected.upstream_model).bind(expected.measured_us)
            .execute(&mut db).await.unwrap();
        assert!(
            Audit::installed(&mut db).await.unwrap()
                == Audit::summarize(stream::iter([Ok(expected)]))
                    .await
                    .unwrap()
        );
        let mut expected = row("fixture-a", "0.1");
        expected.account_points = "1".into();
        sqlx::query("UPDATE legacy_usage_history SET doc=json_set(doc,'$.account_billed_points',1),
            admin_doc=json_set(json_remove(admin_doc,'$.account_stats_cost'),'$.account_rate_multiplier',NULL)")
            .execute(&mut db).await.unwrap();
        assert!(
            Audit::installed(&mut db).await.unwrap()
                == Audit::summarize(stream::iter([Ok(expected)]))
                    .await
                    .unwrap()
        );
    }

    #[tokio::test]
    async fn same_total_from_another_owner_does_not_reconcile() {
        let reconcile = |r| Audit::summarize(stream::iter([Ok(r)]));
        let first = reconcile(row("fixture-a", "0.1000000000")).await.unwrap();
        let renamed = reconcile(row("fixture-b", "0.1")).await.unwrap();
        assert_eq!(first.paid_e10, renamed.paid_e10);
        assert_ne!(first.digest, renamed.digest);
        assert!(first == reconcile(row("fixture-a", "0.1")).await.unwrap());
        let mut changed = row("fixture-a", "0.1");
        changed.account_stats_cost = Some("0.0000000000".into());
        assert_ne!(first.digest, reconcile(changed).await.unwrap().digest);
        let mut changed = row("fixture-a", "0.1");
        changed.account_points = "1.00000000000001".into();
        assert_ne!(first.digest, reconcile(changed).await.unwrap().digest);
        let mut missing = row("fixture-a", "0.1");
        missing.duration_ms = None;
        assert_ne!(first.digest, reconcile(missing).await.unwrap().digest);
        let mut changed = row("fixture-a", "0.1");
        changed.measured_us += 1;
        assert_ne!(first.digest, reconcile(changed).await.unwrap().digest);
        let mut changed = row("fixture-a", "0.1");
        changed.requested_model = changed.upstream_model.take();
        assert_ne!(first.digest, reconcile(changed).await.unwrap().digest);
    }
}
