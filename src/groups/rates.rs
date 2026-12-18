use super::{Error, Result, dto::Discount, fixed::units};
use crate::decimal::Decimal;
use chrono::{DateTime, Datelike, Utc};
use futures_util::TryStreamExt;
use sqlx::SqliteConnection;

pub(crate) struct Profile {
    pub(super) level: i64,
    pub(super) spend7: i128,
    pub(super) spend: i128,
    pub(super) rule: String,
    pub(super) order: i64,
    pub(super) days: i64,
}
#[cfg(test)]
impl Profile {
    pub(crate) fn test_default() -> Self {
        Self {
            level: 10000,
            spend7: 0,
            spend: 0,
            rule: String::new(),
            order: 0,
            days: 7,
        }
    }
}
// Go AddDate keeps the local clock, including its resolution of DST gaps and folds.
pub(crate) fn spend_since(at: DateTime<chrono_tz::Tz>, days: u64) -> DateTime<chrono_tz::Tz> {
    let local = at.naive_local() - chrono::Days::new(days);
    crate::usage_history::wall_instant(local, at.timezone()).with_timezone(&at.timezone())
}

// With 14/30-day rules the top-level window_from remains a fixed 168 hours.
pub(crate) fn profile_since(
    at: DateTime<chrono_tz::Tz>,
    rule_days: i64,
) -> DateTime<chrono_tz::Tz> {
    if rule_days == 7 {
        spend_since(at, 7)
    } else {
        at - chrono::Duration::weeks(1)
    }
}
pub(crate) async fn profile(
    db: &mut SqliteConnection,
    owner: &str,
    now: DateTime<chrono_tz::Tz>,
) -> Result<Profile> {
    let (rule,days):(String,i64)=sqlx::query_as("SELECT r.id,r.window_days FROM user_level_rules r JOIN user_level_assignments a ON a.rule_id=r.id WHERE a.user_id=? AND r.enabled=1").bind(owner).fetch_optional(&mut *db).await?.ok_or(Error::Levels)?;
    let (seven, total) = spend(db, owner, now, days).await?;
    let tiers:Vec<(i64,String,Option<i64>)>=sqlx::query_as("SELECT sort_order,min_spend,multiplier_units FROM user_level_tiers WHERE rule_id=? ORDER BY sort_order").bind(&rule).fetch_all(db).await?;
    let mut chosen = None;
    for (order, minimum, rate) in tiers {
        let min = units(&minimum, 8)?;
        if (order == 0 || total >= min) && chosen.is_none_or(|(old, _, _)| min >= old) {
            chosen = Some((min, rate.unwrap_or(10000), order));
        }
    }
    let (_, level, order) = chosen.ok_or(Error::Levels)?;
    Ok(Profile {
        level,
        rule,
        order,
        days,
        spend: total,
        spend7: seven,
    })
}

pub(super) async fn spend(
    db: &mut SqliteConnection,
    owner: &str,
    now: DateTime<chrono_tz::Tz>,
    days: i64,
) -> Result<(i128, i128)> {
    let mut seven = 0i128;
    let mut total = 0i128;
    let week_start = spend_since(now, 7).timestamp_micros();
    let mut events = sqlx::query_as::<_, (i64, String)>(
        "SELECT at_us,actual_cost FROM usage_cost_events WHERE user_id=? AND at_us>=? AND at_us<?",
    )
    .bind(owner)
    .bind(spend_since(now, days as u64).timestamp_micros())
    .bind(now.timestamp_micros())
    .fetch(&mut *db);
    while let Some((at, cost)) = events.try_next().await? {
        let cost = units(&cost, 10)?;
        if cost > 0 {
            total = total.checked_add(cost).ok_or(Error::Data)?;
            if at >= week_start {
                seven = seven.checked_add(cost).ok_or(Error::Data)?;
            }
        }
    }
    drop(events);
    let round8 = |n: i128| n.checked_add(50).map(|v| v / 100).ok_or(Error::Data);
    Ok((round8(seven)?, round8(total)?))
}

pub(super) struct ActiveDiscount {
    pub coefficient: i128,
    quota: i128,
    stack: bool,
    quota_ceiling: i128,
    pub start: String,
    pub end: String,
}

pub(super) fn window_key(time: DateTime<Utc>) -> String {
    let year = time.year();
    let sign = if year < 0 { "-" } else { "" };
    let base = format!(
        "{sign}{:04}{}",
        year.unsigned_abs(),
        time.format("-%m-%dT%H:%M:%S")
    );
    let nanos = format!("{:09}", time.timestamp_subsec_nanos());
    let fraction = nanos.trim_end_matches('0');
    if fraction.is_empty() {
        format!("{base}Z")
    } else {
        format!("{base}.{fraction}Z")
    }
}

impl ActiveDiscount {
    pub(super) fn factor_e8(&self, level: i64) -> i128 {
        self.coefficient * i128::from(if self.stack { level } else { 10_000 })
    }
}

impl Discount {
    pub(super) fn meets_threshold(&self, spend: i128) -> Result<bool> {
        if !super::dto::positive(&self.activation_spend) {
            return Ok(true);
        }
        let threshold = Decimal::magnitude(&self.activation_spend)
            .and_then(|amount| amount.ceil_units(8))
            .ok_or(Error::Data)?;
        Ok(spend >= threshold)
    }

    pub(super) fn active(&self, now: DateTime<Utc>) -> Result<Option<ActiveDiscount>> {
        let Some((start, end)) = self.window() else {
            return Ok(None);
        };
        if !self.enabled || now < start || now >= end {
            return Ok(None);
        }
        let mut coefficient = units(self.discount_coefficient.as_str(), 4)?;
        if coefficient == 0 {
            coefficient = units(self.multiplier.as_str(), 4)?;
        }
        if !(100..10000).contains(&coefficient) {
            return Ok(None);
        }
        let (quota, quota_ceiling) = match self.personal_quota() {
            Some(raw) => {
                let amount = Decimal::magnitude(raw).ok_or(Error::Data)?;
                let cap = amount
                    .units(8)
                    .filter(|n| *n < 10i128.pow(20))
                    .ok_or(Error::Data)?;
                (cap, amount.ceil_units(8).ok_or(Error::Data)?)
            }
            None => (0, 0),
        };
        Ok(Some(ActiveDiscount {
            stack: self.apply_user_multiplier,
            coefficient,
            quota,
            quota_ceiling,
            start: window_key(start),
            end: window_key(end),
        }))
    }
}

impl ActiveDiscount {
    pub(super) fn exhausted(&self, used: i128) -> bool {
        self.quota_ceiling > 0 && used >= self.quota_ceiling
    }

    pub(super) async fn used(
        &self,
        db: &mut SqliteConnection,
        owner: &str,
        group: &str,
        rule: &str,
    ) -> Result<i128> {
        let used:Option<String>=sqlx::query_scalar("SELECT used_amount FROM user_dynamic_rate_usage WHERE user_id=? AND group_id=? AND rule_id=? AND window_start=?").bind(owner).bind(group).bind(rule).bind(&self.start).fetch_optional(db).await?;
        units(used.as_deref().unwrap_or("0"), 8)
    }
}

impl Profile {
    // Coefficient is represented at scale 8 (level scale 4 times discount scale 4).
    pub(super) async fn coefficient(
        &self,
        db: &mut SqliteConnection,
        owner: &str,
        group: &str,
        rules: &[Discount],
        now: DateTime<Utc>,
    ) -> Result<i128> {
        let winner = self
            .selected_discount(db, owner, group, rules, now, "")
            .await?;
        Ok(winner.map_or(i128::from(self.level) * 10000, |r| {
            r.coefficient
                * i128::from(if r.apply_user_multiplier {
                    self.level
                } else {
                    10000
                })
        }))
    }

    pub(super) async fn selected_discount(
        &self,
        db: &mut SqliteConnection,
        owner: &str,
        group: &str,
        rules: &[Discount],
        now: DateTime<Utc>,
        requested_model: &str,
    ) -> Result<Option<FrozenDiscount>> {
        let eligible = self
            .eligible_discounts(db, owner, group, rules, now, Some(requested_model.trim()))
            .await?;
        Ok(eligible.select(requested_model).cloned())
    }

    pub(super) async fn eligible_discounts(
        &self,
        db: &mut SqliteConnection,
        owner: &str,
        group: &str,
        rules: &[Discount],
        now: DateTime<Utc>,
        scope: Option<&str>,
    ) -> Result<Discounts> {
        let mut discounts = Discounts::default();
        let mut candidates = Vec::new();
        for rule in rules {
            if (rule.model.is_empty() || scope.is_none_or(|m| rule.model == m))
                && rule.enabled
                && rule.meets_threshold(self.spend7)?
                && let Some(active) = rule.active(now)?
            {
                candidates.push((rule.model.as_str(), rule.id.as_str(), active));
            }
        }
        // Exhausted model-specific rules fall through to the group scope.
        candidates.sort_by_key(|(model, id, active)| (*model, active.factor_e8(self.level), *id));
        for (model, id, active) in candidates {
            if discounts.0.contains_key(model) {
                continue;
            }
            if active.quota_ceiling > 0
                && active.exhausted(active.used(db, owner, group, id).await?)
            {
                continue;
            }
            if id.trim().is_empty() {
                return Err(Error::Data);
            }
            discounts.0.insert(
                model.to_owned(),
                FrozenDiscount {
                    rule_id: id.to_owned(),
                    window_start: active.start,
                    coefficient: active.coefficient,
                    apply_user_multiplier: active.stack,
                    dynamic_base_e8: None,
                    quota: FrozenQuota(
                        (active.quota_ceiling == 0 || active.quota > 0).then_some(active.quota),
                    ),
                },
            );
        }
        Ok(discounts)
    }
}

// Only the selected rule is persisted. Other eligible models live for one request.
#[derive(Default)]
pub(crate) struct Discounts(pub(super) std::collections::BTreeMap<String, FrozenDiscount>);

impl Discounts {
    pub(crate) fn select(&self, model: &str) -> Option<&FrozenDiscount> {
        self.0.get(model.trim()).or_else(|| self.0.get(""))
    }
}

fn legacy_stack() -> bool {
    true
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct FrozenDiscount {
    pub rule_id: String,
    pub window_start: String,
    pub coefficient: i128,
    // Missing in pre-101 receipts. Those always used the frozen fallback rate.
    #[serde(default = "legacy_stack")]
    pub apply_user_multiplier: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_base_e8: Option<i64>,
    pub quota: FrozenQuota,
}

// Keep existing integer snapshots, where zero means unlimited. A positive
// cap rounded to zero encodes as null so an older worker cannot post it as unlimited.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct FrozenQuota(Option<i128>);

impl FrozenQuota {
    pub(crate) fn allowance(self, used: i128) -> Option<i128> {
        match self.0 {
            Some(0) => None,
            Some(cap) => Some((cap - used).max(0)),
            None => Some(0),
        }
    }

    pub(crate) fn valid(self) -> bool {
        self.0.is_none_or(|cap| (0..10i128.pow(20)).contains(&cap))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_spend_start_preserves_nanoseconds_in_a_gap_and_a_fold() {
        let zone = chrono_tz::America::New_York;
        for (at, expected) in [
            (
                "2025-03-16T02:30:00.123456789-04:00",
                "2025-03-09T06:30:00.123456789Z",
            ),
            (
                "2025-11-09T01:30:00.123456789-05:00",
                "2025-11-02T05:30:00.123456789Z",
            ),
        ] {
            let local = DateTime::parse_from_rfc3339(at)
                .unwrap()
                .with_timezone(&zone);
            assert_eq!(window_key(spend_since(local, 7).to_utc()), expected);
        }
    }

    #[test]
    fn frozen_quota_keeps_zero_limit_distinct_from_unlimited() {
        for (raw, remaining) in [
            ("0", None),
            ("null", Some(0)),
            ("2", Some(1)),
            ("99999999999999999999", Some(99999999999999999998)),
        ] {
            let quota: FrozenQuota = serde_json::from_str(raw).unwrap();
            assert!(quota.valid());
            assert_eq!(quota.allowance(1), remaining);
            assert_eq!(serde_json::to_string(&quota).unwrap(), raw);
        }
    }

    #[test]
    fn absolute_discount_starts_at_its_utc_instant_and_excludes_the_end() {
        let rule: Discount = serde_json::from_value(serde_json::json!({
            "id":"window","enabled":true,"multiplier":0.5,"discount_coefficient":0.75,
            "start_at":"2026-01-01T08:00:00.000000001+08:00","end_at":"2026-01-01T00:00:01Z"
        }))
        .unwrap();
        let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().to_utc();
        assert!(rule.active(at("2026-01-01T00:00:00Z")).unwrap().is_none());
        let active = rule
            .active(at("2026-01-01T00:00:00.000000001Z"))
            .unwrap()
            .unwrap();
        assert_eq!(active.coefficient, 7500);
        assert_eq!(active.start, "2026-01-01T00:00:00.000000001Z");
        assert!(rule.active(at("2026-01-01T00:00:01Z")).unwrap().is_none());
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;
    use serde_json::json;
    use sqlx::Connection;

    #[tokio::test]
    async fn dynamic_model_priority_and_quota_fallback_are_per_request() {
        let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE user_dynamic_rate_usage(user_id TEXT, group_id TEXT, rule_id TEXT, window_start TEXT, used_amount TEXT)").execute(&mut db).await.unwrap();
        let profile = Profile {
            level: 8000,
            ..Profile::test_default()
        };
        let at = "2026-12-15T00:00:00Z".parse().unwrap();
        let rule = |id, model, coefficient, quota| {
            json!({"id":id,"enabled":true,"model":model,
            "start_at":"2026-01-01T00:00:00Z","end_at":"2027-01-01T00:00:00Z",
            "personal_quota_amount":quota,"discount_coefficient":coefficient})
        };
        let rules: Vec<Discount> = serde_json::from_value(json!([
            rule("default", "", 0.2, 0),
            rule("alias", "Alias/A", 0.7, 3),
            rule("upstream", "mapped", 0.1, 0)
        ]))
        .unwrap();
        let frozen = profile
            .eligible_discounts(&mut db, "u", "g", &rules, at, None)
            .await
            .unwrap();
        let first = profile
            .selected_discount(&mut db, "u", "g", &rules, at, " Alias/A ")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.rule_id, "alias");
        sqlx::query("INSERT INTO user_dynamic_rate_usage VALUES('u','g','alias',?,'3')")
            .bind(&first.window_start)
            .execute(&mut db)
            .await
            .unwrap();
        for (model, expected) in [
            ("Alias/A", "default"),
            ("alias/a", "default"),
            ("", "default"),
            ("mapped", "upstream"),
        ] {
            let next = profile
                .selected_discount(&mut db, "u", "g", &rules, at, model)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(next.rule_id, expected);
        }
        assert_eq!(first.coefficient, 7000);
        // Later quota updates and other turns must not mutate this request's plan.
        for (model, expected) in [
            (" mapped ", "upstream"),
            ("other", "default"),
            ("Alias/A", "alias"),
        ] {
            assert_eq!(frozen.select(model).unwrap().rule_id, expected);
        }
    }

    #[tokio::test]
    async fn dynamic_final_model_reselects_once_from_frozen_plan() {
        let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE groups(id TEXT, rate_units INTEGER, config TEXT)")
            .execute(&mut db)
            .await
            .unwrap();
        let rules = [("A",0.7,true),("B",0.4,false),("C",0.1,true)].map(|(model, coefficient, stack)| json!({
            "id":model,"model":model,"enabled":true,"discount_coefficient":coefficient,
            "start_at":"2026-01-01T00:00:00Z","end_at":"2027-01-01T00:00:00Z","apply_user_multiplier":stack
        }));
        sqlx::query("INSERT INTO groups VALUES('g',15000,?)")
            .bind(json!({"dynamic_rate_rules":rules}).to_string())
            .execute(&mut db)
            .await
            .unwrap();
        let profile = Profile {
            level: 8000,
            ..Profile::test_default()
        };
        let plan = crate::groups::rate_plan_for_profile(
            &mut db,
            "u",
            "g",
            "2026-12-15T00:00:00Z".parse().unwrap(),
            false,
            &profile,
            crate::groups::RateModel::Pending("A"),
        )
        .await
        .unwrap();
        sqlx::query("UPDATE groups SET config='{}'")
            .execute(&mut db)
            .await
            .unwrap();
        let mapping = [("A".into(), "B".into()), ("B".into(), "C".into())].into();
        let target = crate::groups::forwarded_model(&mapping, "A").unwrap();
        let discount = plan.eligible.select(target).unwrap();
        assert_eq!(discount.rule_id, "B");
        assert_eq!(discount.dynamic_base_e8, Some(150_000_000));
        assert_eq!(plan.base_e8, 120_000_000);
        assert_eq!(plan.eligible.select("C").unwrap().dynamic_base_e8, None);
        assert!(plan.eligible.select("unknown").is_none());
        assert_eq!(plan.discount.unwrap().rule_id, "A");
    }
}
