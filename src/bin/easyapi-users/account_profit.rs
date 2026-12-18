use super::{archive::open_copy, receipt_table::ReceiptTable, stage::Stage};
use anyhow::{Result, ensure};
use futures_util::TryStreamExt;
use sqlx::{Connection, PgConnection};
use std::path::Path;

const DAYS: ReceiptTable = ReceiptTable {
    name: "account_profit_daily_rollups",
    frame: "account-profit-day",
    schema_error: "unexpected account profit rollup schema",
    columns: &[
        ("account_id", "account_id", "text", false),
        ("bucket_date", "bucket_date", "date", false),
        (
            "account_name_snapshot",
            "account_name_snapshot",
            "text",
            false,
        ),
        ("request_count", "request_count", "int8", false),
        ("total_tokens", "total_tokens", "int8", false),
        ("revenue_points", "revenue_points", "numeric", false),
        ("cost_usd", "cost_usd", "numeric", false),
        ("profit_points", "profit_points", "numeric", false),
        ("computed_at", "computed_us", "timestamptz", false),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
    ],
};
const SETTINGS: ReceiptTable = ReceiptTable {
    name: "account_profit_settings",
    frame: "account-profit-setting",
    schema_error: "unexpected account profit settings schema",
    columns: &[
        ("account_id", "account_id", "text", false),
        (
            "subscription_cost_points",
            "subscription_cost_points",
            "numeric",
            false,
        ),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
    ],
};
// The account ZIP omits the source timestamps and live session-window metadata.
const CREATION: ReceiptTable = ReceiptTable {
    name: "accounts",
    frame: "account-creation-time",
    schema_error: "unexpected account creation schema",
    columns: &[
        ("id", "account_id", "uuid", false),
        ("platform", "platform", "varchar", false),
        ("type", "account_type", "varchar", false),
        ("parent_account_id", "parent_account_id", "uuid", true),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
        ("deleted_at", "deleted_us", "timestamptz", true),
        ("session_window_start", "start_us", "timestamptz", true),
        ("last_used_at", "last_used_us", "timestamptz", true),
        ("load_factor", "load_factor", "int4", true),
        ("concurrency", "concurrency", "int4", false),
        ("priority", "priority", "int4", false),
        ("rate_multiplier", "rate_multiplier", "numeric", false),
        ("expires_at", "expires_us", "timestamptz", true),
        ("auto_pause_on_expired", "auto_pause", "bool", false),
        ("subscription_tier", "subscription_tier", "varchar", true),
        ("session_window_end", "end_us", "timestamptz", true),
        ("session_window_status", "status", "varchar", true),
        ("rate_limited_at", "limited_us", "timestamptz", true),
        ("rate_limit_reset_at", "reset_us", "timestamptz", true),
        ("overload_until", "overload_us", "timestamptz", true),
        ("status", "account_status", "varchar", false),
        ("schedulable", "schedulable", "bool", false),
        (
            "temp_unschedulable_until",
            "temp_until_us",
            "timestamptz",
            true,
        ),
    ],
};
const COUNTS: &str = "account-profit-counts";
impl Stage {
    pub(super) async fn collect_account_profit(
        &mut self,
        pg: &mut PgConnection,
    ) -> Result<(i64, i64)> {
        DAYS.check(pg).await?;
        SETTINGS.check(pg).await?;
        CREATION.check_required_columns(pg).await?;
        let (days,settings):(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM public.account_profit_daily_rollups),(SELECT count(*) FROM public.account_profit_settings)").fetch_one(&mut *pg).await?;
        let (accounts, deleted): (i64, i64) =
            sqlx::query_as("SELECT count(*),count(deleted_at) FROM public.accounts")
                .fetch_one(&mut *pg)
                .await?;
        self.write_frame(
            COUNTS,
            &serde_json::to_vec(&[days, settings, accounts, deleted])?,
        )?;
        CREATION.collect(pg, self, accounts).await?;
        // Only strings a pinned-version copy request can actually look up.
        let duplicates = "SELECT id::text,extra->>'duplicate_operation_id' FROM public.accounts
             WHERE deleted_at IS NULL AND jsonb_typeof(extra->'duplicate_operation_id')='string'
             AND extra->>'duplicate_operation_id' ~ '^[0-9a-f]{64}$'";
        // The encrypted spool is sequential. Emit the count before the rows
        // from the same read-only snapshot, without buffering the accounts.
        let expected: i64 =
            sqlx::query_scalar(&format!("SELECT count(*) FROM ({duplicates}) AS copies"))
                .fetch_one(&mut *pg)
                .await?;
        self.write_frame("account-duplicate-count", &serde_json::to_vec(&expected)?)?;
        let ordered = format!("{duplicates} ORDER BY id");
        let mut rows = sqlx::query_as::<_, (String, String)>(&ordered).fetch(&mut *pg);
        let mut copies = 0_i64;
        while let Some(row) = rows.try_next().await? {
            self.write_frame(
                &format!("account-duplicate:{copies}"),
                &serde_json::to_vec(&row)?,
            )?;
            copies += 1;
        }
        drop(rows);
        ensure!(
            copies == expected,
            "account duplicate source count mismatch"
        );

        DAYS.collect_ordered(pg, self, days, "account_id,bucket_date")
            .await?;
        SETTINGS
            .collect_ordered(pg, self, settings, "account_id")
            .await?;
        Ok((deleted, accounts - deleted))
    }
    pub(super) async fn install_account_profit(&mut self, path: &Path) -> Result<()> {
        let [days, settings, accounts, deleted]: [i64; 4] =
            serde_json::from_slice(&self.read_frame(COUNTS)?)?;
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        sqlx::query("CREATE TEMP TABLE account_metadata(account_id TEXT PRIMARY KEY,platform TEXT NOT NULL,account_type TEXT NOT NULL,parent_account_id TEXT,created_us INTEGER NOT NULL,updated_us INTEGER NOT NULL,deleted_us INTEGER,start_us INTEGER,end_us INTEGER,status TEXT,limited_us INTEGER,reset_us INTEGER,overload_us INTEGER,account_status TEXT NOT NULL,schedulable INTEGER NOT NULL,temp_until_us INTEGER,last_used_us INTEGER,load_factor INTEGER,subscription_tier TEXT,concurrency INTEGER NOT NULL,priority INTEGER NOT NULL,rate_multiplier TEXT NOT NULL,expires_us INTEGER,auto_pause INTEGER NOT NULL) STRICT, WITHOUT ROWID")
            .execute(&mut *tx).await?;
        CREATION
            .install_into(&mut tx, self, accounts, "account_metadata")
            .await?;
        sqlx::query("INSERT INTO legacy_account_creation_times(account_id,created_us) SELECT account_id,created_us FROM account_metadata").execute(&mut *tx).await?;
        let copies: i64 = serde_json::from_slice(&self.read_frame("account-duplicate-count")?)?;
        for i in 0..copies {
            let row: (String, String) =
                serde_json::from_slice(&self.read_frame(&format!("account-duplicate:{i}"))?)?;
            let saved: (String, String) = sqlx::query_as(
                "INSERT INTO legacy_account_duplicates(account_id,operation_id) VALUES(?,?) RETURNING account_id,operation_id",
            ).bind(&row.0).bind(&row.1).fetch_one(&mut *tx).await?;
            ensure!(
                saved == row,
                "account duplicate operation readback mismatch"
            );
        }
        let inventory = sqlx::query(
            "INSERT INTO legacy_account_duplicate_manifest(singleton,source_id,copies)
            SELECT 1,?,? WHERE (SELECT count(*) FROM legacy_account_duplicates)=?",
        )
        .bind(&self.source)
        .bind(copies)
        .bind(copies)
        .execute(&mut *tx)
        .await?;
        ensure!(
            inventory.rows_affected() == 1,
            "account duplicate inventory mismatch"
        );
        let kinds = sqlx::query(
            "INSERT INTO legacy_account_kinds(account_id,platform,account_type,parent_account_id,updated_us)
             SELECT account_id,platform,account_type,parent_account_id,updated_us FROM account_metadata",
        )
        .execute(&mut *tx)
        .await?;
        ensure!(
            kinds.rows_affected() == accounts as u64,
            "account kind destination count mismatch"
        );
        // Go's Time.Unix() floors times before 1970 as well. SQLite integer division
        // truncates toward zero, so subtract one second for a negative remainder.
        let settings_saved = sqlx::query(
            "INSERT INTO legacy_account_export_settings(account_id,concurrency,priority,rate_multiplier,expires_at,auto_pause)
             SELECT account_id,concurrency,priority,rate_multiplier,expires_us/1000000-(expires_us%1000000<0),auto_pause
             FROM account_metadata WHERE deleted_us IS NULL",
        ).execute(&mut *tx).await?;
        ensure!(
            settings_saved.rows_affected() == (accounts - deleted) as u64,
            "account export settings destination count mismatch"
        );
        let deletions = sqlx::query(
            "INSERT INTO legacy_account_deletions(account_id,deleted_us)
            SELECT account_id,deleted_us FROM account_metadata WHERE deleted_us IS NOT NULL",
        )
        .execute(&mut *tx)
        .await?;
        ensure!(
            deletions.rows_affected() == deleted as u64,
            "account deletion destination count mismatch"
        );
        let tiers = sqlx::query("INSERT INTO legacy_account_tiers(account_id,subscription_tier) SELECT account_id,subscription_tier FROM account_metadata")
            .execute(&mut *tx).await?;
        ensure!(
            tiers.rows_affected() == accounts as u64,
            "account subscription tier destination count mismatch"
        );
        sqlx::query("INSERT INTO legacy_account_load(account_id,last_used_us,load_factor)
            SELECT account_id,last_used_us,load_factor FROM account_metadata WHERE last_used_us IS NOT NULL OR load_factor IS NOT NULL")
            .execute(&mut *tx).await?;
        sqlx::query("INSERT INTO legacy_account_session_windows(account_id,start_us,end_us,status) SELECT account_id,start_us,end_us,status FROM account_metadata WHERE start_us IS NOT NULL OR end_us IS NOT NULL OR status IS NOT NULL").execute(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO legacy_account_deadlines(account_id,limited_us,reset_us,overload_us)
            SELECT account_id,limited_us,reset_us,overload_us FROM account_metadata
            WHERE limited_us IS NOT NULL OR reset_us IS NOT NULL OR overload_us IS NOT NULL",
        )
        .execute(&mut *tx)
        .await?;
        let scheduling = sqlx::query(
            "INSERT INTO legacy_account_scheduling(account_id,status,schedulable,temp_until_us)
            SELECT account_id,account_status,schedulable,temp_until_us FROM account_metadata",
        )
        .execute(&mut *tx)
        .await?;
        ensure!(
            scheduling.rows_affected() == accounts as u64,
            "account scheduling destination count mismatch"
        );
        sqlx::query("DROP TABLE temp.account_metadata")
            .execute(&mut *tx)
            .await?;
        let recorded = sqlx::query(
            "INSERT INTO legacy_account_creation_manifest(singleton,source_id,accounts)
            SELECT 1,?,? WHERE (SELECT count(*) FROM legacy_account_creation_times)=?",
        )
        .bind(&self.source)
        .bind(accounts)
        .bind(accounts)
        .execute(&mut *tx)
        .await?;
        ensure!(
            recorded.rows_affected() == 1,
            "account creation destination count mismatch"
        );
        let export_manifest = sqlx::query(
            "INSERT INTO legacy_account_export_manifest(singleton,accounts)
             SELECT 1,count(*) FROM legacy_account_export_settings HAVING count(*)=?",
        )
        .bind(accounts - deleted)
        .execute(&mut *tx)
        .await?;
        ensure!(
            export_manifest.rows_affected() == 1,
            "account export settings manifest count mismatch"
        );
        DAYS.install_into(&mut tx, self, days, "legacy_account_profit_days")
            .await?;
        SETTINGS
            .install_into(&mut tx, self, settings, "legacy_account_profit_settings")
            .await?;
        let n=sqlx::query("INSERT INTO legacy_account_profit_manifest(singleton,source_id,stored_days,settings)
            SELECT 1,?,?,? WHERE (SELECT count(*) FROM legacy_account_profit_days)=? AND (SELECT count(*) FROM legacy_account_profit_settings)=?")
            .bind(&self.source).bind(days).bind(settings).bind(days).bind(settings).execute(&mut *tx).await?.rows_affected();
        ensure!(n == 1, "account profit destination count mismatch");
        tx.commit().await?;
        Ok(())
    }
}
