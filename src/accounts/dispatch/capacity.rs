//! Native Anthropic minute counters and group-scoped one-hour account bindings.
use super::super::{capacity::limit, crypto, dto::Object};
use crate::auth::keys::Keys;
use serde_json::Value;
use sqlx::SqliteConnection;

pub(crate) fn session_tag(keys: &Keys, session: &str) -> Vec<u8> {
    crypto::tag(keys, b"anthropic-sticky-session-v1", session.as_bytes())
}

#[cfg(feature = "legacy-postgres")]
impl crate::Store {
    pub fn legacy_anthropic_session_tag(&self, session: &str) -> Vec<u8> {
        session_tag(&self.1, session)
    }
}

pub(crate) struct Binding {
    group: String,
    tag: Vec<u8>,
    protect_existing: bool,
    limit: Option<super::sessions::SessionLimit>,
}

impl Binding {
    pub(super) fn new(
        group: Option<&str>,
        tag: &[u8],
        protect_existing: bool,
        limit: Option<super::sessions::SessionLimit>,
    ) -> Self {
        Self {
            group: group.unwrap_or_default().into(),
            tag: tag.to_vec(),
            protect_existing,
            limit,
        }
    }

    pub(crate) async fn admit(
        &self,
        db: &mut SqliteConnection,
        account: &str,
        receipt: &str,
    ) -> Result<(), sqlx::Error> {
        if let Some(limit) = &self.limit {
            limit.register(db, account, &self.tag, receipt).await?;
        }
        self.bind(db, account).await
    }

    pub(crate) async fn release_unserved(
        &self,
        store: &crate::Store,
        receipt: &str,
    ) -> Result<(), sqlx::Error> {
        if self.limit.is_some() {
            // A metered (including partially metered) stream has already promoted its row.
            sqlx::query("DELETE FROM anthropic_account_sessions WHERE receipt_id=?")
                .bind(receipt)
                .execute(&store.0)
                .await?;
        }
        Ok(())
    }

    pub(crate) async fn bind(
        &self,
        db: &mut SqliteConnection,
        account: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM anthropic_session_bindings WHERE (group_key,session_tag) IN (
            SELECT group_key,session_tag FROM anthropic_session_bindings WHERE expires_at<=unixepoch() ORDER BY expires_at LIMIT 64)")
            .execute(&mut *db)
            .await?;
        self.save(db, account, self.protect_existing).await
    }

    async fn save(
        &self,
        db: &mut SqliteConnection,
        account: &str,
        protect_existing: bool,
    ) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO anthropic_session_bindings(group_key,session_tag,account_id,expires_at)
            VALUES(?,?,?,unixepoch()+3600) ON CONFLICT(group_key,session_tag) DO UPDATE SET account_id=excluded.account_id,expires_at=excluded.expires_at,imported_expires_ms=NULL
            WHERE NOT ? OR anthropic_session_bindings.account_id=excluded.account_id OR anthropic_session_bindings.expires_at<=unixepoch()
            OR anthropic_session_bindings.imported_expires_ms<=CAST(round(unixepoch('subsec')*1000) AS INTEGER)")
            .bind(&self.group).bind(&self.tag).bind(account).bind(protect_existing).execute(db).await?;
        Ok(())
    }
}

impl super::Route {
    // Called only in the transaction that first records the terminal meter.
    pub(crate) async fn record_success(
        &self,
        db: &mut SqliteConnection,
    ) -> Result<(), sqlx::Error> {
        if let Some(binding) = &self.session_binding {
            binding.save(db, &self.account_id, true).await?;
        }
        if self
            .direct_oauth
            .as_ref()
            .is_some_and(|account| account.base_rpm > 0)
        {
            increment(db, &self.account_id).await?;
        }
        Ok(())
    }
}

pub(crate) async fn minute_requests(
    store: &crate::Store,
    account: &str,
) -> Result<i64, sqlx::Error> {
    let requests = sqlx::query_scalar(
        "SELECT requests FROM anthropic_account_rpm WHERE account_id=? AND minute=unixepoch()/60",
    )
    .bind(account)
    .fetch_optional(&store.0)
    .await?;
    Ok(requests.unwrap_or_default())
}

async fn increment(db: &mut SqliteConnection, account: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO anthropic_account_rpm(account_id,minute,requests) VALUES(?,unixepoch()/60,1)
        ON CONFLICT(account_id) DO UPDATE SET minute=excluded.minute,
        requests=CASE WHEN minute=excluded.minute THEN requests+1 ELSE 1 END",
    )
    .bind(account)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) fn allows_rpm(
    extra: Option<&Object>,
    concurrency: i64,
    used: i64,
    sticky: bool,
) -> bool {
    let get = |name: &str| extra.and_then(|fields| fields.get(name));
    let base = limit(get("base_rpm"));
    if base == 0 || used < base {
        return true;
    }
    sticky
        && (get("rpm_strategy").and_then(Value::as_str) == Some("sticky_exempt")
            || used
                < base.saturating_add(super::super::capacity::rpm_buffer(extra, concurrency, base)))
}

pub(super) struct WindowCost {
    limit: bigdecimal::BigDecimal,
    reserve: bigdecimal::BigDecimal,
}

fn window_amount(extra: Option<&Object>, key: &str) -> Option<bigdecimal::BigDecimal> {
    let raw = match extra?.get(key)? {
        Value::Number(n) => n.as_str(),
        Value::String(s) => s.trim(),
        _ => return None,
    };
    // Apply the source format's finite positive range before exact arithmetic.
    let range: f64 = raw.parse().ok()?;
    if !range.is_finite() || range <= 0.0 {
        return None;
    }
    let n: bigdecimal::BigDecimal = raw.parse().ok()?;
    (n.fractional_digit_count().unsigned_abs() <= 4096).then_some(n)
}

fn window_reserve(extra: Option<&Object>) -> bigdecimal::BigDecimal {
    window_amount(extra, "window_cost_sticky_reserve").unwrap_or_else(|| 10.into())
}

impl WindowCost {
    pub(super) fn read(extra: Option<&Object>) -> Option<Self> {
        Some(Self {
            limit: window_amount(extra, "window_cost_limit")?,
            reserve: window_reserve(extra),
        })
    }

    pub(super) fn allows(&self, spent_e10: i128, sticky: bool) -> bool {
        let spent = bigdecimal::BigDecimal::new(spent_e10.into(), 10);
        spent < self.limit || sticky && spent < &self.limit + &self.reserve
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn window_cost_uses_exact_standard_cost_and_excludes_the_upper_boundary() {
        let extra = json!({"window_cost_limit":"0.00000000019", "window_cost_sticky_reserve":"0.00000000011"});
        let limit = WindowCost::read(extra.as_object()).unwrap();
        assert!(limit.allows(1, false));
        assert!(!limit.allows(2, false));
        assert!(limit.allows(2, true));
        assert!(!limit.allows(3, true));
    }

    #[test]
    fn base_and_sticky_tiers_respect_configured_and_default_buffers() {
        let mut extra = json!({"base_rpm":15,"max_sessions":2});
        let allows = |extra: &Value, used, sticky| allows_rpm(extra.as_object(), 4, used, sticky);
        assert!(allows(&extra, 14, false));
        assert!(!allows(&extra, 15, false));
        assert!(allows(&extra, 20, true));
        assert!(!allows(&extra, 21, true));
        extra["rpm_sticky_buffer"] = 1.into();
        assert!(allows(&extra, 15, true));
        assert!(!allows(&extra, 16, true));
        extra["rpm_strategy"] = "sticky_exempt".into();
        assert!(allows(&extra, 300, true));
        assert!(!allows(&extra, 300, false));
        extra["base_rpm"] = 0.into();
        assert!(allows(&extra, 300, false));
    }
}
