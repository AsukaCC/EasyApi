use super::{archive::open_copy, receipt_table::ReceiptTable, stage::Stage};
use anyhow::{Result, ensure};
use sqlx::{Connection, PgConnection};
use std::path::Path;

pub(super) const REDEEM_CODES: ReceiptTable = ReceiptTable {
    name: "redeem_codes",
    frame: "redeem-code",
    schema_error: "unexpected redeem code schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("code", "code", "varchar", false),
        ("type", "type", "varchar", false),
        ("value", "value", "numeric", false),
        ("status", "status", "varchar", false),
        ("used_by", "used_by", "uuid", true),
        ("used_at", "used_us", "timestamptz", true),
        ("notes", "notes", "text", true),
        ("created_at", "created_us", "timestamptz", false),
        ("expires_at", "expires_us", "timestamptz", true),
        ("group_id", "group_id", "uuid", true),
        ("validity_days", "validity_days", "int4", false),
        ("bonus_validity_days", "bonus_validity_days", "int4", false),
    ],
};

const CODES: ReceiptTable = ReceiptTable {
    name: "promo_codes",
    frame: "promo-code",
    schema_error: "unexpected promo code schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("code", "code", "varchar", false),
        ("bonus_amount", "bonus_amount", "numeric", false),
        ("bonus_validity_days", "bonus_validity_days", "int4", false),
        ("max_uses", "max_uses", "int4", false),
        ("used_count", "used_count", "int4", false),
        ("status", "status", "varchar", false),
        ("expires_at", "expires_us", "timestamptz", true),
        ("notes", "notes", "text", true),
        ("created_at", "created_us", "timestamptz", false),
        ("updated_at", "updated_us", "timestamptz", false),
    ],
};
const USES: ReceiptTable = ReceiptTable {
    name: "promo_code_usages",
    frame: "promo-code-usage",
    schema_error: "unexpected promo usage schema",
    columns: &[
        ("id", "id", "uuid", false),
        ("promo_code_id", "promo_code_id", "uuid", false),
        ("user_id", "user_id", "uuid", false),
        ("bonus_amount", "bonus_amount", "numeric", false),
        ("used_at", "used_us", "timestamptz", false),
    ],
};

impl Stage {
    pub(super) async fn collect_promos(
        &mut self,
        pg: &mut PgConnection,
        counts: [i64; 2],
    ) -> Result<()> {
        for (table, count) in [CODES, USES].into_iter().zip(counts) {
            table.check(pg).await?;
            self.write_frame(table.name, &count.to_be_bytes())?;
            table.collect(pg, self, count).await?;
        }
        Ok(())
    }
    pub(super) async fn install_promos(&mut self, path: &Path) -> Result<()> {
        let mut db = open_copy(path).await?;
        let mut tx = db.begin().await?;
        for table in [CODES, USES] {
            let count = i64::from_be_bytes(self.read_frame(table.name)?.as_slice().try_into()?);
            table.install(&mut tx, self, count).await?;
            let actual: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {}", table.name))
                .fetch_one(&mut *tx)
                .await?;
            ensure!(count == actual, "promo records count mismatch");
        }
        tx.commit().await?;
        db.close().await?;
        Ok(())
    }
}
