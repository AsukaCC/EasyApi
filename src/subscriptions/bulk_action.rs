use super::*;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{IgnoredAny, MapAccess, Visitor},
};

// Field order and omitempty are part of the digest for prior Go confirmations.
#[derive(Default, Serialize)]
pub(super) struct Input {
    subscription_ids: Vec<String>,
    action: String,
    #[serde(skip_serializing_if = "zero")]
    days: i64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    daily: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    weekly: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    monthly: bool,
}
fn zero(days: &i64) -> bool {
    *days == 0
}

impl<'de> Deserialize<'de> for Input {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Input;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a bulk subscription action object")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Input, M::Error> {
                let mut v = Input::default();
                while let Some(k) = map.next_key::<String>()? {
                    match k.to_ascii_lowercase().as_str() {
                        "subscription_ids" => {
                            v.subscription_ids = map
                                .next_value::<Option<Vec<Option<String>>>>()?
                                .unwrap_or_default()
                                .into_iter()
                                .map(Option::unwrap_or_default)
                                .collect()
                        }
                        "action" => {
                            if let Some(s) = map.next_value()? {
                                v.action = s
                            }
                        }
                        "days" => {
                            if let Some(n) = map.next_value()? {
                                v.days = n
                            }
                        }
                        "daily" => {
                            if let Some(b) = map.next_value()? {
                                v.daily = b
                            }
                        }
                        "weekly" => {
                            if let Some(b) = map.next_value()? {
                                v.weekly = b
                            }
                        }
                        "monthly" => {
                            if let Some(b) = map.next_value()? {
                                v.monthly = b
                            }
                        }
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(v)
            }
        }
        d.deserialize_map(Fields)
    }
}
impl admin_batch::Batch for Input {
    const PREFIX: &'static str = "admin_bulk_action";
    const PATH: &'static str = "bulk-action";
    const ROWS: &'static str = "results";
    fn ids(&self) -> &[String] {
        &self.subscription_ids
    }
    fn action(&self) -> Option<&Self> {
        Some(self)
    }
    fn check(&self) -> Result<()> {
        let bad = |r, m| Error::Rejected(StatusCode::BAD_REQUEST, r, m);
        if !(1..=100).contains(&self.subscription_ids.len()) {
            return Err(bad(
                "INVALID_BULK_SUBSCRIPTIONS",
                "subscription_ids must contain between 1 and 100 IDs",
            ));
        }
        if self.subscription_ids.iter().any(|id| id.trim().is_empty()) {
            return Err(bad(
                "INVALID_SUBSCRIPTION_ID",
                "subscription IDs must not be empty",
            ));
        }
        match self.action.as_str() {
            "extend" if self.days == 0 || !(-36500..=36500).contains(&self.days) => Err(bad(
                "INVALID_ADJUSTMENT_DAYS",
                "days must be nonzero and between -36500 and 36500",
            )),
            "reset_quota" if !(self.daily || self.weekly || self.monthly) => Err(bad(
                "INVALID_INPUT",
                "at least one of resetDaily, resetWeekly, or resetMonthly must be true",
            )),
            "revoke" | "restore" | "extend" | "reset_quota" => Ok(()),
            _ => Err(bad(
                "INVALID_SUBSCRIPTION_ACTION",
                "action must be extend, reset_quota, revoke, or restore",
            )),
        }
    }
}
impl Input {
    pub(super) async fn apply(
        &self,
        db: &mut SqliteConnection,
        actor: &str,
        raw: &str,
        zone: Tz,
    ) -> Result<Value> {
        let canonical = admin::canonical(raw);
        let id = canonical.as_deref().unwrap_or(raw);
        match self.action.as_str() {
            "extend" => {
                extend::apply(
                    db,
                    id,
                    self.days,
                    DateTime::<Utc>::from(std::time::SystemTime::now()).timestamp_micros(),
                    zone,
                )
                .await?
            }
            "reset_quota" => {
                reset_quota::apply(
                    db,
                    id,
                    reset_quota::Input {
                        daily: self.daily,
                        weekly: self.weekly,
                        monthly: self.monthly,
                    },
                    zone,
                    admin::Projection::MutationReceipt,
                )
                .await?
            }
            "revoke" => {
                lifecycle::apply::<false>(db, actor, id, zone, admin::Projection::MutationReceipt)
                    .await?
            }
            "restore" => {
                lifecycle::apply::<true>(db, actor, id, zone, admin::Projection::MutationReceipt)
                    .await?
            }
            _ => return Err(Error::Internal),
        };
        Ok(json!({"subscription_id":raw,"success":true}))
    }
}
