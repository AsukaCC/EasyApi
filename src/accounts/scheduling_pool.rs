//! The account lookup scope is independent of the group used to authorize and price a request.
use sqlx::SqliteConnection;

pub(crate) struct Pool {
    // NULL selects ungrouped accounts. An empty array selects no accounts.
    pub(super) group_ids_json: Option<String>,
    pub(super) platform_wide: bool,
}

impl Pool {
    pub fn group(group: Option<&str>) -> Self {
        Self::for_mode(group, false)
    }

    pub fn for_mode(group: Option<&str>, simple: bool) -> Self {
        Self {
            group_ids_json: group.map(|id| serde_json::json!([id]).to_string()),
            platform_wide: simple,
        }
    }

    pub async fn for_token_count(
        db: &mut SqliteConnection,
        groups: &[String],
        scheduling_group: Option<&str>,
        user: &str,
        simple: bool,
        now_us: i64,
    ) -> sqlx::Result<Self> {
        if groups.len() <= 1 {
            return Ok(Self::for_mode(scheduling_group, simple));
        }
        let eligible: String = sqlx::query_scalar(
            "SELECT json_group_array(g.id) FROM managed_groups g
             WHERE g.id IN (SELECT value FROM json_each(?1)) AND g.status='active' AND g.deleted_at IS NULL
               AND CASE WHEN g.subscription_type='subscription' THEN ?2 OR EXISTS (
                    SELECT 1 FROM user_subscriptions s WHERE s.user_id=?3 AND s.group_id=g.id
                      AND s.deleted_at IS NULL AND s.status='active' AND s.expires_at_us>?4)
                   ELSE NOT g.is_exclusive OR EXISTS (
                    SELECT 1 FROM user_allowed_groups a WHERE a.user_id=?3 AND a.group_id=g.id) END")
            .bind(serde_json::json!(groups).to_string()).bind(simple).bind(user).bind(now_us)
            .fetch_one(db).await?;
        Ok(Self {
            group_ids_json: Some(eligible),
            platform_wide: false,
        })
    }

    // Refresh and entitlement probes release the admission transaction for network I/O.
    // Recheck the original Key binding and the chosen group's access before using its account.
    pub async fn for_bound_group(
        db: &mut SqliteConnection,
        key: &str,
        primary: &str,
        selected: &str,
        simple: bool,
    ) -> sqlx::Result<Self> {
        let eligible: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM personal_keys k
             JOIN users u ON u.id=k.user_id AND u.deleted_at IS NULL AND u.status='active'
             JOIN managed_groups p ON p.id=k.group_id AND p.deleted_at IS NULL AND p.status='active'
             JOIN managed_groups g ON g.id=?3 AND g.deleted_at IS NULL AND g.status='active'
             WHERE k.id=?1 AND k.group_id=?2 AND k.deleted_at IS NULL
               AND (g.id=k.group_id OR g.id IN (SELECT value FROM json_each(k.ordered_groups)))
               AND k.status IN ('active','expired','quota_exhausted')
               AND (p.subscription_type='subscription' OR NOT p.is_exclusive OR EXISTS (
                 SELECT 1 FROM user_allowed_groups a WHERE a.user_id=u.id AND a.group_id=p.id))
               AND CASE WHEN g.subscription_type='subscription' THEN EXISTS (
                 SELECT 1 FROM user_subscriptions s WHERE s.user_id=u.id AND s.group_id=g.id
                     AND s.deleted_at IS NULL AND s.status='active' AND s.expires_at_us>?4)
                 ELSE NOT g.is_exclusive OR EXISTS (SELECT 1 FROM user_allowed_groups a
                     WHERE a.user_id=u.id AND a.group_id=g.id) END)",
        )
        .bind(key)
        .bind(primary)
        .bind(selected)
        .bind(
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).timestamp_micros(),
        )
        .fetch_one(db)
        .await?;
        if !eligible {
            return Err(sqlx::Error::RowNotFound);
        }
        Ok(Self::for_mode(Some(selected), simple))
    }
}

// Each caller also restricts the provider, status and supported account types.
macro_rules! includes {
    ($account:literal, $group:literal, $wide:literal) => {
        concat!(
            "(",
            $wide,
            " OR (",
            $group,
            " IS NULL AND NOT EXISTS (
            SELECT 1 FROM upstream_account_groups b WHERE b.account_id=",
            $account,
            "))
            OR EXISTS (SELECT 1 FROM upstream_account_groups b WHERE b.account_id=",
            $account,
            " AND b.group_id IN (SELECT value FROM json_each(",
            $group,
            "))))"
        )
    };
}
pub(crate) use includes;
