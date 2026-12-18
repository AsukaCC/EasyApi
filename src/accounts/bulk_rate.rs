use super::{Error, Result, crypto};
use crate::{auth::keys::Keys, decimal::Decimal};
use futures_util::TryStreamExt;
use sqlx::SqliteConnection;

pub(super) struct Rate {
    pub negative: bool,
    units: Option<i64>,
}

impl Rate {
    pub fn decode(raw: &str) -> Result<Option<Self>> {
        if raw == "null" {
            return Ok(None);
        }
        // Gin binds float64 and pq sends its shortest round-trip decimal to PG.
        let Some(wire) = raw
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
        else {
            let kind = match raw.as_bytes()[0] {
                b'"' => "string",
                b't' | b'f' => "bool",
                b'{' => "object",
                b'[' => "array",
                _ => &format!("number {raw}"),
            };
            return Err(Error::JsonBinding(format!(
                "json: cannot unmarshal {kind} into Go struct field BulkUpdateAccountsRequest.rate_multiplier of type float64"
            )));
        };
        let magnitude = Decimal::magnitude(&wire).ok_or(Error::Storage)?;
        let units = magnitude
            .units(4)
            .filter(|n| *n <= 9_999_999_999)
            .map(|n| n as i64);
        Ok(Some(Self {
            negative: wire.as_str().starts_with('-') && !magnitude.digits.is_empty(),
            units,
        }))
    }

    pub async fn apply(
        &self,
        db: &mut SqliteConnection,
        keys: &Keys,
        live: &[String],
    ) -> Result<()> {
        let targets = serde_json::to_string(live).map_err(|_| Error::Storage)?;
        let mut rows = sqlx::query_as::<_, (String, Vec<u8>)>(
            "SELECT account_id,envelope FROM upstream_account_data
             WHERE account_id IN (SELECT value FROM json_each(?))",
        )
        .bind(&targets)
        .fetch(&mut *db);
        let mut conflicts = 0;
        while let Some((id, envelope)) = rows.try_next().await? {
            let fields = crypto::open(keys, &id, &envelope)?;
            if fields
                .extra
                .as_ref()
                .and_then(|e| e.get("upstream_billing_rate_sync_enabled"))
                .and_then(|v| v.as_bool())
                == Some(true)
            {
                conflicts += 1;
            }
        }
        drop(rows);
        if conflicts > 0 {
            return Err(Error::RateSyncBulkConflict(conflicts));
        }
        let units = self.units.ok_or(Error::Storage)?;
        sqlx::query("UPDATE upstream_account_data SET rate_units=? WHERE account_id IN (SELECT value FROM json_each(?))")
            .bind(units).bind(targets).execute(db).await?;
        Ok(())
    }
}
