use super::{Error, Result, charts::Total, repo::cost_e10};
use crate::groups::{point_number, point_units};
use serde_json::{Value, json};

#[derive(sqlx::FromRow)]
pub(super) struct Measures {
    input_tokens: i64,
    output_tokens: i64,
    cache_create: i64,
    cache_read: i64,
    base_cost: String,
    actual_cost: String,
    account_base: Option<String>,
    rate: String,
}
impl Measures {
    pub(super) fn price_sql(archive: bool) -> &'static str {
        if archive {
            // JSON -> retains the numeric literal; ->> can round it through SQLite REAL.
            "nullif(m.admin_doc->'account_stats_cost','null') AS account_base, coalesce(nullif(m.admin_doc->'account_rate_multiplier','null'),'1') AS rate"
        } else {
            "m.account_stats_cost AS account_base, CAST(m.account_rate_e4 AS TEXT) AS rate"
        }
    }
    pub(super) fn usage_costs(&self, archive: bool) -> Result<(i128, i128)> {
        Ok((
            cost_e10(&self.base_cost, archive)?,
            cost_e10(&self.actual_cost, archive)?,
        ))
    }
    pub(super) fn tokens(&self) -> [i64; 4] {
        [
            self.input_tokens,
            self.output_tokens,
            self.cache_create,
            self.cache_read,
        ]
    }
    pub(super) fn account_cost(&self, base: i128, archive: bool) -> Result<i128> {
        let account_base = self
            .account_base
            .as_deref()
            .map(|s| cost_e10(s, true))
            .transpose()?
            .unwrap_or(base);
        let rate = if archive {
            point_units(&self.rate, 4).map_err(|_| Error::Storage)?
        } else {
            self.rate.parse().map_err(|_| Error::Storage)?
        };
        account_base
            .checked_mul(rate)
            .filter(|n| *n >= 0)
            .ok_or(Error::Storage)
    }
}
#[derive(Default)]
pub(super) struct Bucket {
    pub(super) total: Total,
    pub(super) account: i128,
}
impl Bucket {
    pub(super) fn window(&self) -> Value {
        json!({"requests":self.total.requests,"tokens":self.total.tokens,
            "cost":point_number(self.account,14),"standard_cost":point_number(self.total.base,10),
            "user_cost":point_number(self.total.paid,10)})
    }
    pub(super) fn add(
        &mut self,
        e: &Measures,
        (base, paid, account): (i128, i128, i128),
    ) -> Result<()> {
        self.total.add(e.tokens(), base, paid)?;
        self.account = self.account.checked_add(account).ok_or(Error::Storage)?;
        Ok(())
    }
    pub(super) fn row(&self, tokens: bool) -> Value {
        let mut v = self.total.row(tokens);
        v["account_cost"] = json!(point_number(self.account, 14));
        v
    }
}
