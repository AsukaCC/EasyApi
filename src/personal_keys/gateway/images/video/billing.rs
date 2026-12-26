use super::*;

#[derive(sqlx::FromRow)]
pub(super) struct Job {
    pub account_id: String,
    pub upstream_model: String,
    pub(super) billing_model: String,
    pub(super) model: String,
    pub(super) seconds: Option<i64>,
    pub(super) resolution: String,
    pub(super) created_us: i64,
    pub(super) user_id: String,
    pub(super) key_id: String,
    pub(super) group_id: String,
    pub(super) payload_tag: Vec<u8>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(in crate::personal_keys::gateway) struct Meter {
    price: Price,
    seconds: i64,
    resolution: String,
    endpoint: String,
    account_cost: Option<BigDecimal>,
    request_id: String,
    billing_model: String,
}
impl Meter {
    pub(in crate::personal_keys::gateway) fn costs(
        &self,
        rate: i64,
    ) -> Result<(BigDecimal, Amount, Option<BigDecimal>)> {
        if !(1..=15).contains(&self.seconds) || rate < 0 || self.price.unit < BigDecimal::from(0) {
            return Err(Error::storage());
        }
        let base = self.price.total(self.seconds);
        let actual = amount(&base * BigDecimal::new(rate.into(), 8))?;
        Ok((base, actual, self.account_cost.clone()))
    }
}
